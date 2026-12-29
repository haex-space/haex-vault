//! A vault with one installed extension that has a backend, for the tests of spec 110: the
//! frame session, the call context and the bundle are the real ones; only the component is a
//! fixture (`fixtures.rs`).

// The tests read and write registry rows directly to set up and disturb a state.
#![allow(clippy::disallowed_methods)]

use std::sync::{Arc, Mutex};

use haex_crdt::Database;
use serde_json::Value;
use uuid::Uuid;

use crate::extensions::bridge::dispatch::{CallContext, Emit};
use crate::extensions::host::ExtensionHost;
use crate::extensions::registry::effective::effective_bundle;
use crate::extensions::registry::install::install;
use crate::passwords::test_support::open_test_vault;
use crate::storage::known_devices;
use crate::vault_gate::{VaultDb, VaultGate};

/// Signs the bundles of these tests only; derived from a public seed, never trusted elsewhere.
pub(crate) fn key(seed: u8) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
}

pub(crate) fn public_key(seed: u8) -> String {
    key(seed)
        .verifying_key()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The publisher keys of the two test extensions.
pub(crate) const BACKED: u8 = 110;
pub(crate) const CALENDAR: u8 = 7;

/// The table of the extension `calendar`, quoted for SQL.
pub(crate) fn events() -> String {
    format!("\"{}__calendar__events\"", public_key(CALENDAR))
}

/// What a permission names to read every table of `calendar`.
pub(crate) fn calendar_tables() -> String {
    format!("{}__calendar__*", public_key(CALENDAR))
}

pub(crate) const COMPONENT_PATH: &str = "backend/backend.wasm";
pub(crate) const BACKEND: &str =
    r#"{"component":"backend/backend.wasm","world":"haex:backend@0.1.0"}"#;

/// A signed bundle of the extension `name` with `permissions` (the manifest's JSON), an optional
/// `backend` block with its component at [`COMPONENT_PATH`], and an optional migration.
fn bundle_of(
    seed: u8,
    name: &str,
    permissions: &str,
    backend: Option<(&str, &[u8])>,
    migration: Option<String>,
) -> Vec<u8> {
    bundle_versioned(seed, name, "1.0.0", permissions, backend, migration)
}

pub(crate) fn bundle_versioned(
    seed: u8,
    name: &str,
    version: &str,
    permissions: &str,
    backend: Option<(&str, &[u8])>,
    migration: Option<String>,
) -> Vec<u8> {
    try_bundle(seed, name, version, permissions, backend, migration).expect("bundle")
}

/// [`bundle_versioned`] that gives the format's refusal back: the builder checks the manifest with
/// the same rules as the verifier, so a bad `backend` block is refused already at signing.
pub(crate) fn try_bundle(
    seed: u8,
    name: &str,
    version: &str,
    permissions: &str,
    backend: Option<(&str, &[u8])>,
    migration: Option<String>,
) -> Result<Vec<u8>, haex_bundle::BundleError> {
    let block = backend.map_or(String::new(), |(block, _)| format!(r#","backend":{block}"#));
    let migrations = migration
        .as_ref()
        .map_or(String::new(), |_| r#","migrationsDir":"db""#.to_owned());
    let manifest = haex_bundle::jcs::parse_restricted(&format!(
        r#"{{"name":"{name}","version":"{version}","displayName":"{name}","permissions":{permissions}{migrations}{block}}}"#
    ))
    .expect("manifest");
    let mut files = vec![haex_bundle::Entry {
        path: "index.html".into(),
        data: b"<!doctype html><title>t</title>".to_vec(),
    }];
    if let Some((_, component)) = backend {
        files.push(haex_bundle::Entry {
            path: COMPONENT_PATH.into(),
            data: component.to_vec(),
        });
    }
    if let Some(sql) = migration {
        files.push(haex_bundle::Entry {
            path: "db/0000_init.sql".into(),
            data: sql.into_bytes(),
        });
    }
    haex_bundle::build_archive(files, manifest, &key(seed))
}

/// A signed bundle of the extension `name` whose manifest carries `local_data` as its `localData`
/// field (spec 112 R6), verbatim; none: no such field.
pub(crate) fn bundle_with_local_data(seed: u8, name: &str, local_data: Option<&str>) -> Vec<u8> {
    let field = local_data.map_or(String::new(), |block| format!(r#","localData":{block}"#));
    let manifest = haex_bundle::jcs::parse_restricted(&format!(
        r#"{{"name":"{name}","version":"1.0.0","displayName":"{name}","permissions":{{}}{field}}}"#
    ))
    .expect("manifest");
    let files = vec![haex_bundle::Entry {
        path: "index.html".into(),
        data: b"<!doctype html><title>t</title>".to_vec(),
    }];
    haex_bundle::build_archive(files, manifest, &key(seed)).expect("bundle")
}

/// [`bundle`] that gives the format's refusal back.
pub(crate) fn try_backend_bundle(
    component: &[u8],
    backend: &str,
) -> Result<Vec<u8>, haex_bundle::BundleError> {
    try_bundle(
        BACKED,
        "backed",
        "1.0.0",
        "{}",
        Some((backend, component)),
        None,
    )
}

/// A bundle of the extension `backed` with `component` at [`COMPONENT_PATH`], the manifest
/// `backend` block `backend` (none: no block, no component file) and `permissions` as the
/// manifest's JSON.
pub(crate) fn bundle(component: &[u8], backend: Option<&str>, permissions: &str) -> Vec<u8> {
    bundle_of(
        BACKED,
        "backed",
        permissions,
        backend.map(|block| (block, component)),
        None,
    )
}

#[derive(Default)]
pub(crate) struct Recorded(pub Mutex<Vec<(String, Value)>>);

impl Emit for Recorded {
    fn emit(&self, event: &str, payload: Value) {
        self.0
            .lock()
            .expect("lock")
            .push((event.to_owned(), payload));
    }
}

pub(crate) struct Setup {
    _dir: tempfile::TempDir,
    pub db: Database,
    pub vault: VaultDb,
    /// The gate `vault` belongs to: a test closes the vault session through it.
    pub gate: VaultGate,
    pub ctx: CallContext,
    pub recorded: Arc<Recorded>,
    pub extension: Uuid,
    pub bundle_id: Uuid,
    /// The extension `calendar` of [`setup_pair`], which has a table `backed` may be allowed to read.
    pub calendar: Option<Uuid>,
}

/// The extension installed with `component` and the standard `backend` block.
pub(crate) fn setup(component: &[u8]) -> Setup {
    setup_bundle(&bundle(component, Some(BACKEND), "{}"))
}

/// An extension without a `backend` block.
pub(crate) fn setup_without_backend() -> Setup {
    setup_bundle(&bundle(&[], None, "{}"))
}

/// Install `bytes` and open a frame of it.
pub(crate) fn setup_bundle(bytes: &[u8]) -> Setup {
    let (dir, db) = open_test_vault();
    let gate = VaultGate::new();
    let vault = gate.vault_db(Arc::new(db.clone())).expect("vault");
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    let extension = install(&vault, bytes, vec![], false, device, 1)
        .expect("install")
        .ids
        .extension_id;
    let bundle_id = vault
        .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
        .expect("read")
        .expect("an effective bundle")
        .bundle_id;
    let host = Arc::new(ExtensionHost::default());
    let session = host.frames.open(extension, bundle_id, "tab-1");
    let recorded = Arc::new(Recorded::default());
    let ctx = CallContext {
        db: vault.clone(),
        host,
        session,
        device,
        backend_deadline: None,
        emitter: Arc::clone(&recorded) as Arc<dyn Emit>,
    };
    Setup {
        _dir: dir,
        db,
        vault,
        gate,
        ctx,
        recorded,
        extension,
        bundle_id,
        calendar: None,
    }
}

/// The extension `backed` at `version` with `component`: an update of [`setup`]'s extension.
pub(crate) fn bundle_at(component: &[u8], version: &str) -> Vec<u8> {
    bundle_versioned(
        BACKED,
        "backed",
        version,
        "{}",
        Some((BACKEND, component)),
        None,
    )
}

impl Setup {
    /// Install another extension with a backend in the same vault and host; returns its id.
    pub(crate) fn install_backend(&self, seed: u8, name: &str, component: &[u8]) -> Uuid {
        let bytes = bundle_of(seed, name, "{}", Some((BACKEND, component)), None);
        install(&self.vault, &bytes, vec![], false, self.ctx.device, 5)
            .expect("install")
            .ids
            .extension_id
    }

    /// A frame of `extension`, as its page would call.
    pub(crate) fn ctx_of(&self, extension: Uuid) -> CallContext {
        let bundle = self
            .vault
            .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
            .expect("read")
            .expect("an effective bundle")
            .bundle_id;
        CallContext {
            session: self.ctx.host.frames.open(extension, bundle, "tab"),
            ..self.ctx.clone()
        }
    }

    /// Grant `backed` the right to `action` on `target` of the database.
    pub(crate) fn grant(&self, action: &str, target: &str) {
        crate::extensions::commands::permissions::set(
            &self.vault,
            self.ctx.device,
            crate::extensions::commands::permissions::PermissionSetArgs {
                extension_id: self.extension.to_string(),
                kind: "database".into(),
                action: action.into(),
                target: target.into(),
                status: "granted".into(),
                replaces: None,
            },
            4,
        )
        .expect("grant");
    }

    /// How many permission questions went to the user.
    pub(crate) fn questions(&self) -> usize {
        self.recorded
            .0
            .lock()
            .expect("lock")
            .iter()
            .filter(|(event, _)| event == "extension-permission-request")
            .count()
    }
}

/// `backed` with `component`, next to `calendar`, which has a table `events` with one row. `backed`
/// declares nothing and holds no grant, so a read of the calendar's table asks the user.
pub(crate) fn setup_pair(component: &[u8]) -> Setup {
    let calendar = bundle_of(
        CALENDAR,
        "calendar",
        "{}",
        None,
        Some(format!(
            "CREATE TABLE `{}__calendar__events` (`id` text PRIMARY KEY NOT NULL, `title` text);",
            public_key(CALENDAR)
        )),
    );
    let backed = bundle(component, Some(BACKEND), "{}");
    let (dir, db) = open_test_vault();
    let gate = VaultGate::new();
    let vault = gate.vault_db(Arc::new(db.clone())).expect("vault");
    let device = vault
        .read_blocking(|q| known_devices::list_devices(q))
        .expect("devices")[0]
        .vault_device_uuid;
    let calendar_id = install(&vault, &calendar, vec![], false, device, 1)
        .expect("install calendar")
        .ids
        .extension_id;
    let extension = install(&vault, &backed, vec![], false, device, 2)
        .expect("install backed")
        .ids
        .extension_id;
    let host = Arc::new(ExtensionHost::default());
    crate::extensions::registry::lifecycle::reconcile(&vault, &host, device, 3).expect("reconcile");
    let recorded = Arc::new(Recorded::default());
    let bundle_id = vault
        .read_blocking(move |q| effective_bundle(q, extension).map_err(Into::into))
        .expect("read")
        .expect("an effective bundle")
        .bundle_id;
    let session = host.frames.open(extension, bundle_id, "tab-1");
    let s = Setup {
        _dir: dir,
        db,
        vault: vault.clone(),
        gate,
        ctx: CallContext {
            db: vault,
            host,
            session,
            device,
            backend_deadline: None,
            emitter: Arc::clone(&recorded) as Arc<dyn Emit>,
        },
        recorded,
        extension,
        bundle_id,
        calendar: Some(calendar_id),
    };
    // One row in the calendar's table, written by the calendar's own frame.
    let row = crate::extensions::bridge::dispatch::call(
        &s.ctx_of(calendar_id),
        "extension_database_execute",
        &serde_json::json!({ "sql": format!("INSERT INTO {} (id, title) VALUES ('e1', 'Standup')", events()) }),
    );
    assert!(row.is_ok(), "{row:?}");
    s
}
