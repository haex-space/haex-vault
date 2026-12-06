//! The first migrations of the haex-vault schema, 0016 to 0021 (part B): the identity, the model and the
//! chat tables with their SQL written inline. Split from `migrations.rs`, which keeps the ordered `MigrationSource`.
//! The SQL is frozen: a changed byte is a different migration.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// Registers the migrations of this part in `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    // Voice control (spec 008): a provider row now serves either the `chat`
    // capability (existing rows) or the new `transcription` capability (the
    // bundled local Whisper adapter, and optionally a user-configured
    // external STT service). `find_local_provider` narrows on this column
    // too (providers/local.rs) — without it, adding the local transcription
    // row would make that lookup ambiguous between the two `kind = 'local'`
    // rows. Bumps HAEX_TRIGGER_VERSION to 8.
    m.insert(
        MigrationName::from("0016_providers_add_capability"),
        "ALTER TABLE providers ADD COLUMN capability TEXT NOT NULL DEFAULT 'chat';".to_string(),
    );

    // Autonomous Delegate Mode (spec 009): a `chat_messages` row now records
    // which `AutonomyMode` its turn ran under — `standard`/`ungated`/
    // `gated_permissive`, or `NULL` for legacy and non-delegate rows
    // (data-model.md Decision B). Bumps HAEX_TRIGGER_VERSION to 9.
    m.insert(
        MigrationName::from("0017_chat_messages_add_autonomy_mode"),
        "ALTER TABLE chat_messages ADD COLUMN autonomy_mode TEXT;".to_string(),
    );

    // Unified model capabilities (spec 012): one JSON `ModelCapabilities`
    // record per model (reasoning control, accepted attachment kinds, an
    // adapter hint). `NULL` means "not determined yet" — never "unsupported"
    // — so pre-existing rows need no backfill here; provider rows are filled
    // by their next refresh and local rows by `backfill_local_capabilities`.
    // Bumps HAEX_TRIGGER_VERSION to 10.
    m.insert(
        MigrationName::from("0018_models_add_capabilities"),
        "ALTER TABLE models ADD COLUMN capabilities_json TEXT;".to_string(),
    );

    // Workspace-Shell (spec 015): `workspaces` (no name column — the UI
    // shows "Workspace N" from `position`, FR-019), `shell_windows` and
    // `shell_window_tabs`. Single-column foreign keys target `workspaces
    // (workspace_id)` / `shell_windows(window_id)` via their own `UNIQUE`
    // constraint (research.md R2, confirmed by the CRDT-transformer table-
    // constraint pass-through check in `migrations_tests.rs`), so deleting a
    // workspace or window cascades to its windows/tabs at the database
    // level (I7). All three tables also carry the ADR-0001 FK to
    // `known_devices(vault_device_uuid) ON DELETE CASCADE`. Bumps
    // HAEX_TRIGGER_VERSION to 11.
    m.insert(
        MigrationName::from("0019_shell_layout"),
        "CREATE TABLE workspaces (\
            vault_device_uuid TEXT NOT NULL \
              REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE, \
            workspace_id TEXT NOT NULL UNIQUE, \
            position INTEGER NOT NULL, \
            PRIMARY KEY (vault_device_uuid, workspace_id)\
         );\n\
         --> statement-breakpoint\n\
         CREATE INDEX idx_workspaces_device_position \
         ON workspaces (vault_device_uuid, position);\n\
         --> statement-breakpoint\n\
         CREATE TABLE shell_windows (\
            vault_device_uuid TEXT NOT NULL \
              REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE, \
            window_id TEXT NOT NULL UNIQUE, \
            workspace_id TEXT NOT NULL \
              REFERENCES workspaces(workspace_id) ON DELETE CASCADE, \
            x INTEGER NOT NULL, \
            y INTEGER NOT NULL, \
            width INTEGER NOT NULL, \
            height INTEGER NOT NULL, \
            is_minimized INTEGER NOT NULL DEFAULT 0, \
            is_maximized INTEGER NOT NULL DEFAULT 0, \
            stack_order INTEGER NOT NULL, \
            active_tab_id TEXT NOT NULL, \
            PRIMARY KEY (vault_device_uuid, window_id)\
         );\n\
         --> statement-breakpoint\n\
         CREATE INDEX idx_shell_windows_device_workspace \
         ON shell_windows (vault_device_uuid, workspace_id);\n\
         --> statement-breakpoint\n\
         CREATE TABLE shell_window_tabs (\
            vault_device_uuid TEXT NOT NULL \
              REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE, \
            tab_id TEXT NOT NULL, \
            window_id TEXT NOT NULL \
              REFERENCES shell_windows(window_id) ON DELETE CASCADE, \
            app_id TEXT NOT NULL, \
            position INTEGER NOT NULL, \
            PRIMARY KEY (vault_device_uuid, tab_id)\
         );\n\
         --> statement-breakpoint\n\
         CREATE INDEX idx_shell_window_tabs_device_window_position \
         ON shell_window_tabs (vault_device_uuid, window_id, position);"
            .to_string(),
    );

    // Opt-in session restore (spec 022-session-restore, research R5/R6).
    // Drops the three spec 015 tables, children first: `DROP TABLE`'s
    // implicit delete fires no triggers, so no delete markers reach other
    // devices, and dropping a child before its parent keeps the parent's
    // drop from cascading into a CRDT table (a `DELETE` on a CRDT table
    // fails here — migrations run before the HLC is initialized). Saved
    // sessions move to the device-local `wm_sessions_no_sync` (one JSON
    // row per device; `_no_sync` keeps it out of sync entirely). The
    // maintenance row asks the first open to `VACUUM` the dropped
    // content out of the file's free pages. No `HAEX_TRIGGER_VERSION`
    // bump: dropping a CRDT table and adding `_no_sync` tables install no
    // triggers.
    m.insert(
        MigrationName::from("0020_wm_session_no_sync"),
        "DROP TABLE shell_window_tabs;\n\
         --> statement-breakpoint\n\
         DROP TABLE shell_windows;\n\
         --> statement-breakpoint\n\
         DROP TABLE workspaces;\n\
         --> statement-breakpoint\n\
         CREATE TABLE wm_sessions_no_sync (\
            vault_device_uuid TEXT PRIMARY KEY NOT NULL, \
            session_json TEXT NOT NULL, \
            updated_at TEXT NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE holzi_maintenance_no_sync (\
            task TEXT PRIMARY KEY NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         INSERT INTO holzi_maintenance_no_sync (task) \
         VALUES ('vacuum_after_legacy_wm_drop');"
            .to_string(),
    );

    // Own-device sync (spec 024, data-model.md, research R2/R3). The
    // placeholder secret of `vault_identity` moves to the device-local
    // `vault_identity_secret_no_sync` as the seed the real identity is derived
    // from after open (`sync::keys::ensure_vault_identity`); it is copied,
    // never regenerated. `vault_identity` is then rebuilt without `privkey`:
    // its placeholder row never had an HLC and never synced, and `DROP TABLE`
    // fires no triggers, so no delete marker reaches other devices (as in
    // 0020). The rebuilt table stays empty until the identity is published
    // with its first HLC. The other tables are new. Bumps
    // HAEX_TRIGGER_VERSION to 12: the rebuilt and the four new CRDT tables
    // need their triggers on every existing vault.
    m.insert(
        MigrationName::from("0021_own_device_sync"),
        "CREATE TABLE vault_identity_secret_no_sync (\
            id INTEGER PRIMARY KEY CHECK (id = 1), \
            privkey BLOB NOT NULL CHECK (length(privkey) = 32)\
         );\n\
         --> statement-breakpoint\n\
         INSERT OR IGNORE INTO vault_identity_secret_no_sync (id, privkey) \
         SELECT id, privkey FROM vault_identity WHERE id = 1 AND length(privkey) = 32;\n\
         --> statement-breakpoint\n\
         DROP TABLE vault_identity;\n\
         --> statement-breakpoint\n\
         CREATE TABLE vault_identity (\
            id INTEGER PRIMARY KEY CHECK (id = 1), \
            pubkey BLOB NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE device_keys_no_sync (\
            installation_uuid TEXT PRIMARY KEY NOT NULL, \
            device_secret BLOB NOT NULL CHECK (length(device_secret) = 32), \
            device_pubkey BLOB NOT NULL CHECK (length(device_pubkey) = 32), \
            endpoint_secret BLOB NOT NULL CHECK (length(endpoint_secret) = 32), \
            endpoint_id BLOB NOT NULL CHECK (length(endpoint_id) = 32), \
            created_at INTEGER NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE device_lists (\
            list_hash BLOB PRIMARY KEY NOT NULL, \
            generation INTEGER NOT NULL, \
            payload BLOB NOT NULL, \
            signature BLOB NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE vault_key_generations (\
            key_id BLOB PRIMARY KEY NOT NULL, \
            scope TEXT NOT NULL, \
            generation INTEGER NOT NULL, \
            created_by BLOB NOT NULL, \
            created_at INTEGER NOT NULL, \
            device_list_hash BLOB NOT NULL, \
            authorization BLOB NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE vault_key_envelopes (\
            key_id BLOB NOT NULL, \
            recipient BLOB NOT NULL, \
            sender BLOB NOT NULL, \
            envelope TEXT NOT NULL, \
            device_list_hash BLOB NOT NULL, \
            authorization BLOB NOT NULL, \
            PRIMARY KEY (key_id, recipient)\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE vault_content_keys_no_sync (\
            key_id BLOB PRIMARY KEY NOT NULL, \
            generation INTEGER NOT NULL, \
            key BLOB NOT NULL CHECK (length(key) = 32)\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE sync_progress_no_sync (\
            origin TEXT PRIMARY KEY NOT NULL, \
            max_hlc TEXT NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE pending_links_no_sync (\
            link_id BLOB PRIMARY KEY NOT NULL, \
            peer_device_pubkey BLOB NOT NULL, \
            new_list_hash BLOB NOT NULL, \
            new_list_payload BLOB NOT NULL, \
            new_list_signature BLOB NOT NULL, \
            role TEXT NOT NULL CHECK (role IN ('main', 'linked')), \
            resume_secret BLOB NOT NULL, \
            state TEXT NOT NULL \
              CHECK (state IN ('transferring', 'awaiting_publication', 'completed')), \
            created_at INTEGER NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE admission_requests (\
            device_pubkey BLOB PRIMARY KEY NOT NULL, \
            vault_device_uuid TEXT NOT NULL, \
            endpoint_id BLOB NOT NULL, \
            name TEXT NOT NULL, \
            requested_at INTEGER NOT NULL, \
            signature BLOB NOT NULL, \
            state TEXT NOT NULL\
         );\n\
         --> statement-breakpoint\n\
         CREATE TABLE device_presence_no_sync (\
            device_pubkey BLOB PRIMARY KEY NOT NULL, \
            last_seen INTEGER NOT NULL, \
            endpoint_addr BLOB, \
            problem TEXT CHECK (problem IN ('incompatible_version', 'duplicate'))\
         );"
        .to_string(),
    );
}
