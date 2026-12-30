//! Which device-local table belongs to which kind, and what a person may do with it (spec 112, R2, R3).
//!
//! The list is kept by hand, on purpose: adding a table that stays on the device without saying what
//! it is fails the test over a migrated vault (`identity/migrations_local_data_tests.rs`), which names
//! the table and this file. The default is **protected**; a line moves to clearable only when someone
//! wrote down what the person loses, and the line then carries that loss in its texts.

use super::extension_kinds::Declarations;
use super::{Class, KindId, Scope};
use crate::extensions::ids::{extension_id, ExtensionTable};

/// The suffix that marks a table as one that does not sync (ADR 0001).
pub const NO_SYNC_SUFFIX: &str = "_no_sync";

/// One kind of device-local data that the app itself defines.
#[derive(Debug, PartialEq, Eq)]
pub struct KindDef {
    pub id: &'static str,
    pub scope: Scope,
    pub class: Class,
}

const fn kind(id: &'static str, scope: Scope, class: Class) -> KindDef {
    KindDef { id, scope, class }
}

use Class::{Clearable, Protected};
use Scope::{Shared, Vault};

/// Every kind of the app; the classification of data-model.md.
pub const KINDS: &[KindDef] = &[
    kind("diagnostic-log", Vault, Clearable),
    kind("message-history", Vault, Clearable),
    kind("self-test", Vault, Clearable),
    kind("self-test-state", Vault, Protected),
    kind("extension-logs", Vault, Clearable),
    kind("folder-choices", Vault, Clearable),
    kind("agent-log", Vault, Clearable),
    kind("dev-extensions", Vault, Clearable),
    kind("sync-history", Vault, Clearable),
    kind("window-session", Vault, Clearable),
    kind("chat-files-cache", Vault, Protected),
    kind("models", Shared, Clearable),
    kind("cache", Shared, Clearable),
    kind("pending-attachments", Shared, Protected),
    kind("pending-shared-files", Shared, Protected),
    kind("device-keys", Vault, Protected),
    kind("chat-ratchet", Vault, Protected),
    kind("chat-delivery", Vault, Protected),
    kind("chat-gate", Vault, Protected),
    kind("migration-journals", Vault, Protected),
    kind("sync-state", Vault, Protected),
    kind("sync-rules", Vault, Protected),
    kind("interrupted-copies", Vault, Protected),
    kind("device-settings", Vault, Protected),
    kind("contacts-link", Vault, Protected),
    kind("encrypted-folders", Vault, Protected),
    kind("agent-browser", Vault, Protected),
    kind("brain", Vault, Protected),
    kind("storage-tests", Vault, Protected),
    kind("crdt-state", Vault, Protected),
    kind("agent-host", Shared, Protected),
    kind("installation", Shared, Protected),
    kind("other-files", Shared, Protected),
];

/// Every device-local table of the app and the kind it belongs to.
pub const TABLES: &[(&str, &str)] = &[
    ("haex_message_history_no_sync", "message-history"),
    ("selftest_runs_no_sync", "self-test"),
    ("selftest_results_no_sync", "self-test"),
    ("selftest_state_no_sync", "self-test-state"),
    ("extension_logs_no_sync", "extension-logs"),
    ("extension_folder_choices_no_sync", "folder-choices"),
    ("haex_mcp_agent_log_no_sync", "agent-log"),
    ("dev_extensions_no_sync", "dev-extensions"),
    ("dev_extension_kv_no_sync", "dev-extensions"),
    ("dev_extension_permissions_no_sync", "dev-extensions"),
    ("haex_sync_runs_no_sync", "sync-history"),
    ("haex_sync_run_items_no_sync", "sync-history"),
    ("wm_sessions_no_sync", "window-session"),
    ("chat_attachment_files_no_sync", "chat-files-cache"),
    ("chat_blobs_no_sync", "chat-files-cache"),
    ("chat_group_parts_no_sync", "chat-files-cache"),
    ("device_keys_no_sync", "device-keys"),
    ("vault_content_keys_no_sync", "device-keys"),
    ("vault_identity_secret_no_sync", "device-keys"),
    ("link_join_resume_no_sync", "device-keys"),
    ("chat_ratchet_account_no_sync", "chat-ratchet"),
    ("chat_ratchet_peers_no_sync", "chat-ratchet"),
    ("chat_ratchet_sessions_no_sync", "chat-ratchet"),
    ("chat_key_records_no_sync", "chat-ratchet"),
    ("chat_wraps_seen_no_sync", "chat-ratchet"),
    ("chat_outbox_no_sync", "chat-delivery"),
    ("chat_outbox_sealed_no_sync", "chat-delivery"),
    ("chat_relay_cursors_no_sync", "chat-delivery"),
    ("chat_gate_notices_no_sync", "chat-gate"),
    ("chat_gate_received_answers_no_sync", "chat-gate"),
    ("chat_gate_answer_sequences_no_sync", "chat-gate"),
    ("extension_migrations_applied_no_sync", "migration-journals"),
    ("extension_purges_applied_no_sync", "migration-journals"),
    ("haex_maintenance_no_sync", "migration-journals"),
    ("haex_app_migrations_no_sync", "migration-journals"),
    ("haex_crdt_migrations_no_sync", "migration-journals"),
    // haex-crdt 0.6 keeps held groups and the progress per origin itself (spec 118).
    ("haex_crdt_held_groups_no_sync", "sync-state"),
    ("haex_crdt_held_rows_no_sync", "sync-state"),
    ("haex_crdt_origin_progress_no_sync", "sync-state"),
    ("haex_sync_rules_no_sync", "sync-rules"),
    ("haex_sync_rule_files_no_sync", "sync-rules"),
    ("haex_sync_rule_pending_no_sync", "sync-rules"),
    ("haex_files_interrupted_no_sync", "interrupted-copies"),
    ("haex_diagnostic_log_no_sync", "device-settings"),
    ("device_presence_no_sync", "device-settings"),
    ("haex_file_device_access_no_sync", "device-settings"),
    ("haex_contacts_phone_known_no_sync", "contacts-link"),
    ("haex_contacts_kept_apart_no_sync", "contacts-link"),
    ("pending_links_no_sync", "contacts-link"),
    ("encrypted_folder_entries_no_sync", "encrypted-folders"),
    ("encrypted_folder_heads_no_sync", "encrypted-folders"),
    ("haex_agent_browser_no_sync", "agent-browser"),
    // haex-brain T066: where this device keeps the brain's archived files, and the search indexes of
    // the brain's claims and pages.
    ("blob_location_no_sync", "brain"),
    ("claim_fts_no_sync", "brain"),
    ("page_fts_no_sync", "brain"),
    ("haex_agent_profile_notice_no_sync", "device-settings"),
    ("storage_tests_no_sync", "storage-tests"),
    ("haex_crdt_configs_no_sync", "crdt-state"),
    ("haex_crdt_dirty_tables_no_sync", "crdt-state"),
    ("haex_crdt_resend_no_sync", "crdt-state"),
    ("haex_crdt_dropped_columns_no_sync", "crdt-state"),
];

/// The definition of a kind of the app, `None` for an extension's kind or an unknown id.
pub fn kind_def(id: &str) -> Option<&'static KindDef> {
    KINDS.iter().find(|def| def.id == id)
}

/// The kind a table belongs to, as if no extension declared any table safe to delete: every
/// device-local table of an extension is then in its `extension-data:<id>` kind. See
/// [`kind_of_table_with`].
pub fn kind_of_table(name: &str) -> Option<KindId> {
    kind_of_table_with(name, &Declarations::default())
}

/// The kind a table belongs to: a table of the app by the list, a device-local table of an extension
/// by its prefix, into `extension-cache:<id>` when the extension's manifest declares it safe to
/// delete and into `extension-data:<id>` otherwise (spec 112 R6). `None` for a table that stays on
/// the device and has no kind, which the test over a migrated vault turns into a failure, and for a
/// table that syncs.
pub fn kind_of_table_with(name: &str, declarations: &Declarations) -> Option<KindId> {
    if let Some((_, kind)) = TABLES.iter().find(|(table, _)| *table == name) {
        return Some(KindId::new(*kind));
    }
    if !name.to_ascii_lowercase().ends_with(NO_SYNC_SUFFIX) {
        return None;
    }
    let table = ExtensionTable::parse(name).ok()?;
    let id = extension_id(&table.prefix.public_key, &table.prefix.name);
    Some(if declarations.declares(id, &table.table) {
        KindId::extension_cache(id)
    } else {
        KindId::extension_data(id)
    })
}

/// The class of a kind. Of an extension's two kinds, what its signed manifest declares safe is
/// clearable and the rest is at own risk (spec 112 R6). `None` for an unknown id.
pub fn class_of(id: &KindId) -> Option<Class> {
    if id.extension_id().is_some() {
        return Some(if id.is_extension_cache() {
            Class::Clearable
        } else {
            Class::AtOwnRisk
        });
    }
    kind_def(id.as_str()).map(|def| def.class)
}

/// The scope of a kind, `None` for an unknown id.
pub fn scope_of(id: &KindId) -> Option<Scope> {
    if id.extension_id().is_some() {
        return Some(Scope::Vault);
    }
    kind_def(id.as_str()).map(|def| def.scope)
}
