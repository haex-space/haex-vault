//! Tauri-managed application state: single-slot active instance.
//!
//! Contract: `tauri-commands.md` — only one active instance per app process (FR-022, now enforced
//! by refusal rather than a switch: spec 013 FR-010, ADR 0003). `install` is the one place that
//! publishes a handle, under the same lock as the gate's own `Idle` → `Active` transition, so the
//! two never disagree.
//!
//! The slot is private to this module (spec 013): requests reach the vault through
//! [`AppState::database`], which hands out a [`VaultDb`] that the gate's tracker counts, and the
//! lifecycle commands publish and remove the handle through the methods below.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use haex_crdt::Database;

use crate::error::{HaexError, Result};
use crate::passwords::clipboard::ClipboardClearer;
use crate::passwords::import::registry::ImportRegistry;
use crate::passwords::pass::previews::PassImportPreviews;
use crate::passwords::usage::UsageRegistry;
use crate::vault_gate::{VaultDb, VaultGate};

/// Handle to the currently-active instance's runtime. Dropping the last
/// `Arc<Database>` clone releases haex-crdt's fs2 lock as a consequence
/// of the last-Arc drop.
pub struct ActiveInstanceHandle {
    /// Instance name (matches the file basename without `.db`).
    pub name: String,
    /// haex-crdt handle. Requests get it through [`AppState::database`] as a tracked
    /// [`VaultDb`]; the close drops this reference once every tracked clone is gone, or at the
    /// drain limit, and the process ends either way.
    pub database: Arc<Database>,
}

/// The Tauri-managed application state.
pub struct AppState {
    /// `None` on boot; published once by `create_instance`/`open_instance` (a second attempt is
    /// refused by the gate before either reaches here); cleared by `close_instance`.
    active_instance: Mutex<Option<ActiveInstanceHandle>>,
    /// Serializes relay preference persistence with applying the new set to
    /// the running endpoint.
    sync_servers_update: tokio::sync::Mutex<()>,
    /// The gate whose tracker counts every `VaultDb` this state hands out, and whose phase
    /// `install` advances in the same breath as publishing.
    gate: VaultGate,
    /// The pending clearing of the clipboard after a password manager copy (spec 034, FR-006).
    clipboard: ClipboardClearer,
    /// The haex-vault functions that report entries of the password manager as in use (FR-034).
    usage: Arc<UsageRegistry>,
    /// The import of the password manager that is running, if any (spec 034, US7).
    password_import: Arc<ImportRegistry>,
    /// The passes read from files and waiting for the user's choice (spec 092, FR-031).
    pass_imports: Arc<PassImportPreviews>,
    /// Announces changed vault tables to Rust subscribers (spec 017; `vault_events`).
    vault_changes: crate::vault_events::VaultChanges,
    /// Frame sessions and started bundles of extensions (spec 017).
    extensions: Arc<crate::extensions::host::ExtensionHost>,
    /// Whether the open vault is the published test vault (spec 111 FR-005). Set once at the unlock
    /// after the check, cleared by the close; whatever syncs, links or shares reads it.
    published_test_vault: AtomicBool,
    /// False until the published-vault check finishes. Mutations are refused while the result is
    /// unknown, including the window between installing the database and completing that check.
    published_test_vault_classified: AtomicBool,
}

impl AppState {
    /// Creates application state with no active instance.
    pub fn new(gate: VaultGate) -> Self {
        let children = gate.children();
        Self {
            active_instance: Mutex::new(None),
            sync_servers_update: tokio::sync::Mutex::new(()),
            gate,
            clipboard: ClipboardClearer::new(),
            usage: Arc::new(UsageRegistry::new()),
            password_import: ImportRegistry::new(),
            pass_imports: PassImportPreviews::new(),
            vault_changes: crate::vault_events::changes_channel(),
            extensions: {
                let extensions = Arc::new(crate::extensions::host::ExtensionHost::default());
                // Spec 017 US11: a vault close ends the shells of extensions with its other children.
                extensions.shells.set_children(children.clone());
                // Spec 055 R16: the agent of a subscription that runs a model job ends with it.
                extensions.set_model_children(children);
                extensions
            },
            published_test_vault: AtomicBool::new(false),
            published_test_vault_classified: AtomicBool::new(false),
        }
    }

    /// The registry in which a haex-vault function registers that it uses entries (spec 034, FR-034).
    pub fn usage(&self) -> Arc<UsageRegistry> {
        Arc::clone(&self.usage)
    }

    /// The slot of the password manager import and the flag that cancels it.
    pub fn password_import(&self) -> Arc<ImportRegistry> {
        Arc::clone(&self.password_import)
    }

    /// The passes read from files and waiting for the user's choice (spec 092).
    pub fn pass_imports(&self) -> Arc<PassImportPreviews> {
        Arc::clone(&self.pass_imports)
    }

    /// The announcements of changed vault tables for Rust subscribers (spec 017).
    pub fn vault_changes(&self) -> &crate::vault_events::VaultChanges {
        &self.vault_changes
    }

    /// The extension host of this process (spec 017).
    pub fn extensions(&self) -> Arc<crate::extensions::host::ExtensionHost> {
        Arc::clone(&self.extensions)
    }

    /// Records that the open vault is the published test vault, or not (spec 111 T015).
    pub fn set_published_test_vault(&self, published: bool) {
        self.published_test_vault.store(published, Ordering::SeqCst);
        self.published_test_vault_classified
            .store(true, Ordering::SeqCst);
    }

    /// Returns to the protected unknown state before a new vault is published or after it closes.
    fn clear_published_test_vault_classification(&self) {
        self.published_test_vault_classified
            .store(false, Ordering::SeqCst);
        self.published_test_vault.store(false, Ordering::SeqCst);
    }

    /// Whether the open vault is the published test vault.
    pub fn is_published_test_vault(&self) -> bool {
        self.published_test_vault.load(Ordering::SeqCst)
    }

    /// Whether this session finished checking the published-vault identity.
    pub fn published_test_vault_classified(&self) -> bool {
        self.published_test_vault_classified.load(Ordering::SeqCst)
    }

    /// Whether a published-vault restriction applies, including while its identity is unknown.
    pub fn published_vault_is_restricted(&self) -> bool {
        !self.published_test_vault_classified() || self.is_published_test_vault()
    }

    /// The refusal of everything that syncs, links a device or shares in the published test vault
    /// (spec 111 FR-005, SC-004). Each entry point calls it first, before it opens a connection or
    /// writes a row.
    pub fn ensure_not_published_test_vault(&self) -> Result<()> {
        if self.published_vault_is_restricted() {
            return Err(HaexError::PublishedTestVault);
        }
        Ok(())
    }

    /// The clearer of the clipboard; a close clears what it still holds (spec 034, FR-006).
    pub fn clipboard(&self) -> &ClipboardClearer {
        &self.clipboard
    }

    /// Holds the relay-settings update lock across persistence and runtime
    /// application so concurrent settings writes cannot interleave.
    pub(crate) async fn lock_sync_servers(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.sync_servers_update.lock().await
    }

    fn slot(&self, context: &str) -> Result<MutexGuard<'_, Option<ActiveInstanceHandle>>> {
        self.active_instance
            .lock()
            .map_err(|e| HaexError::CrdtInit {
                reason: format!("active_instance mutex poisoned{context}: {e}"),
            })
    }

    /// The active vault's database as a tracked handle, [`HaexError::VaultClosed`] once a close
    /// has started, or [`HaexError::NoActiveInstance`] if no instance is open.
    pub fn database(&self) -> Result<VaultDb> {
        self.gate.with_admission(|admission| {
            let guard = self.slot("")?;
            let handle = guard.as_ref().ok_or(HaexError::NoActiveInstance)?;
            Ok(admission.vault_db(Arc::clone(&handle.database)))
        })
    }

    /// The gate whose tracker counts this state's database handles, for commands that race their
    /// long work against the close, and whose `ensure_can_open`/`begin_session` this state's own
    /// `install` defers to instead of keeping a second, separate notion of "is one active".
    pub fn gate(&self) -> &VaultGate {
        &self.gate
    }

    /// The name of the active instance, if any.
    pub fn active_name(&self) -> Result<Option<String>> {
        Ok(self.slot("")?.as_ref().map(|active| active.name.clone()))
    }

    /// Publishes `handle`, running `commit` under the same lock right before the publish (an
    /// error from `commit` leaves the slot empty), then moving the gate `Idle` → `Active` in the
    /// same breath. [`HaexError::VaultAlreadyActive`] or [`HaexError::VaultClosed`] if the gate
    /// is not `Idle` — from a second `install` racing this one (exactly one wins) or a close
    /// already under way.
    pub fn install(
        &self,
        handle: ActiveInstanceHandle,
        commit: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let mut guard = self.slot(" during publish")?;
        commit()?;
        self.clear_published_test_vault_classification();
        self.gate.begin_session()?;
        *guard = Some(handle);
        Ok(())
    }

    /// Removes and returns the active handle so the close can drop it once no clone is left.
    pub fn take(&self) -> Result<Option<ActiveInstanceHandle>> {
        let taken = self.slot("")?.take();
        self.clear_published_test_vault_classification();
        Ok(taken)
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new(VaultGate::new())
    }
}
