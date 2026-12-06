//! The first migrations of the haex-vault schema, 0001 to 0015 (part A): the identity, the model and the
//! chat tables with their SQL written inline. Split from `migrations.rs`, which keeps the ordered `MigrationSource`.
//! The SQL is frozen: a changed byte is a different migration.

use std::collections::BTreeMap;

use haex_crdt::MigrationName;

/// Registers the migrations of this part in `m`.
pub(super) fn register(m: &mut BTreeMap<MigrationName, String>) {
    // vault_identity — singleton row inserted at Genesis by the bootstrap
    // hook. Never mutated after Genesis; copied along with the .db, so
    // every replica of the same vault shares the row by construction.
    m.insert(
        MigrationName::from("0001_vault_identity"),
        "CREATE TABLE vault_identity (\
            id INTEGER PRIMARY KEY CHECK (id = 1), \
            pubkey BLOB NOT NULL, \
            privkey BLOB NOT NULL\
         );"
        .to_string(),
    );

    // known_devices — one row per (vault × installation). `installation_uuid`
    // is the immutable primary key carried in CRDT `row_pks`; the further
    // columns are plain CRDT-tracked fields. See contract §"Vault identity
    // and device model" for why installation_uuid is a PK, not a mutable
    // column update.
    m.insert(
        MigrationName::from("0002_known_devices"),
        "CREATE TABLE known_devices (\
            installation_uuid TEXT PRIMARY KEY NOT NULL, \
            vault_device_uuid TEXT NOT NULL UNIQUE, \
            alias TEXT, \
            first_seen INTEGER NOT NULL\
         );"
        .to_string(),
    );

    // providers — one row per configured provider. `kind` decides how the
    // row is used: `local` = mistralrs GGUF (credentials NULL, base_url
    // NULL), `api_key` = external HTTP API (credentials required),
    // `cli_delegate` = spawn an external CLI (credentials NULL, base_url
    // holds the CLI binary name or path). Credentials sync per operator
    // decision 2026-09-08 (plan §"Anbietermodelle").
    m.insert(
        MigrationName::from("0003_providers"),
        "CREATE TABLE providers (\
            id TEXT PRIMARY KEY NOT NULL, \
            kind TEXT NOT NULL, \
            name TEXT NOT NULL, \
            base_url TEXT, \
            credentials BLOB, \
            created_at INTEGER NOT NULL\
         );"
        .to_string(),
    );

    // models — cache of the models each provider exposes. For local
    // providers, one row per catalog entry the user has picked or
    // downloaded. `fetched_at` is the last catalog/API refresh in epoch
    // milliseconds; NULL for entries seeded from the built-in catalog
    // before any refresh has happened. `context_window` is best-effort
    // metadata for the pre-flight length check (plan §"Anbietermodelle":
    // "Überschreitet der Verlauf das Kontextfenster … scheitert die
    // Anfrage").
    m.insert(
        MigrationName::from("0004_models"),
        "CREATE TABLE models (\
            id TEXT PRIMARY KEY NOT NULL, \
            provider_id TEXT NOT NULL, \
            name TEXT NOT NULL, \
            context_window INTEGER, \
            fetched_at INTEGER\
         );"
        .to_string(),
    );

    // chat_threads — one row per conversation. `last_provider_id` /
    // `last_model_id` record what was most recently used so a new
    // message can prefill the selector; individual messages carry their
    // own provider/model (plan §"Anbietermodelle": mid-conversation
    // model switch keeps per-message attribution).
    m.insert(
        MigrationName::from("0005_chat_threads"),
        "CREATE TABLE chat_threads (\
            id TEXT PRIMARY KEY NOT NULL, \
            title TEXT NOT NULL, \
            last_provider_id TEXT, \
            last_model_id TEXT, \
            created_at INTEGER NOT NULL, \
            updated_at INTEGER NOT NULL\
         );"
        .to_string(),
    );

    // chat_messages — one row per finalised message. `parent_id` tracks
    // conversation branching (plan §"Datenmodell": Elternbezüge erhalten
    // Verzweigungen). `finish_reason` is one of 'complete' | 'cancelled'
    // | 'error'; in-flight generations are NOT stored here — they live
    // in `app_settings_no_sync` (later slice) and only land here on
    // finalisation.
    m.insert(
        MigrationName::from("0006_chat_messages"),
        "CREATE TABLE chat_messages (\
            id TEXT PRIMARY KEY NOT NULL, \
            thread_id TEXT NOT NULL, \
            parent_id TEXT, \
            role TEXT NOT NULL, \
            content TEXT NOT NULL, \
            provider_id TEXT, \
            model_id TEXT, \
            prompt_tokens INTEGER, \
            completion_tokens INTEGER, \
            finish_reason TEXT, \
            created_at INTEGER NOT NULL\
         );"
        .to_string(),
    );

    // device_downloaded_models_no_sync — this installation's GGUF file
    // registry. NOT synced (plan §"Datenmodell": local file paths, and
    // model bytes stay under `AppLocalData/models/`, never in Git or in
    // the sync payload). `id` matches `models.id` for the corresponding
    // catalog entry. `relative_path` is relative to
    // `AppLocalData/models/` so the same row is portable across the
    // sandboxing rules of desktop, Android and iOS.
    m.insert(
        MigrationName::from("0007_device_downloaded_models_no_sync"),
        "CREATE TABLE device_downloaded_models_no_sync (\
            id TEXT PRIMARY KEY NOT NULL, \
            relative_path TEXT NOT NULL, \
            size_bytes INTEGER NOT NULL, \
            sha256 TEXT, \
            verified_at INTEGER NOT NULL\
         );"
        .to_string(),
    );

    // list_messages and chat history assembly filter by thread and order by
    // creation time. Keep the lookup bounded as a thread grows. This is a
    // new migration so the already-issued 0007 migration remains immutable.
    m.insert(
        MigrationName::from("0008_chat_messages_thread_index"),
        "CREATE INDEX idx_chat_messages_thread \
         ON chat_messages (thread_id, created_at, id);"
            .to_string(),
    );

    // `load_local_model` needs a tokenizer repo to feed mistralrs. Until
    // this migration it was looked up from the built-in catalog only,
    // which meant arbitrary HuggingFace downloads (via
    // `download_model_from_hf` with a caller-supplied `tokenizer_repo`)
    // could not be loaded after a restart — the value was thrown away.
    // Column is NULL for api_key/cli_delegate rows (they do not tokenize
    // locally) and is set on download / import going forward. Pre-existing
    // catalog rows are back-filled lazily by `models::commands` on the
    // next `list_installed_models` call.
    m.insert(
        MigrationName::from("0009_models_add_tokenizer_repo"),
        "ALTER TABLE models ADD COLUMN tokenizer_repo TEXT;".to_string(),
    );

    // API-key providers must retain the adapter/vendor they belong to. A
    // nullable value keeps older rows readable while refresh rejects those
    // rows until they are explicitly migrated to a supported adapter.
    m.insert(
        MigrationName::from("0010_providers_add_adapter"),
        "ALTER TABLE providers ADD COLUMN adapter TEXT;".to_string(),
    );

    // Preferences — namespaced key/value entries per-device or vault-wide.
    // Composite PK on `(vault_device_uuid, key)` with a hard FK to
    // `known_devices(vault_device_uuid) ON DELETE CASCADE` implements the
    // ADR-0001 convention: retiring a device automatically cleans up its
    // preference rows without any Retire-command needing to know about
    // this table. The nil UUID is the vault-scope sentinel — bootstrap
    // ensures the sentinel row exists in `known_devices` so vault-wide
    // preferences can reference it. Multi-statement via the drizzle
    // breakpoint so the index lands with the table under one migration.
    m.insert(
        MigrationName::from("0011_preferences"),
        "CREATE TABLE preferences (\
            vault_device_uuid TEXT NOT NULL \
              REFERENCES known_devices(vault_device_uuid) ON DELETE CASCADE, \
            key TEXT NOT NULL, \
            value TEXT, \
            PRIMARY KEY (vault_device_uuid, key)\
         );\n\
         --> statement-breakpoint\n\
         CREATE INDEX idx_preferences_key ON preferences (key, vault_device_uuid);"
            .to_string(),
    );

    // Retires `device_downloaded_models_no_sync`. The filesystem under
    // `<AppLocalData>/models/<slug>/<file.gguf>` is now the authority
    // for "installed on this device" (spec 002 §"Installed model",
    // data-model.md, research.md §Entscheidung 4). Callers move to the
    // filesystem-scan path in `list_installed_models` and the shared
    // `models::paths::canonical_model_file` selector before this
    // migration removes the table.
    m.insert(
        MigrationName::from("0012_drop_device_downloaded_models_no_sync"),
        "DROP TABLE device_downloaded_models_no_sync;".to_string(),
    );

    // idempotency_key — set only on the user-message row of a
    // `send_message` call (contract §send_message). The partial unique
    // index allows unlimited NULLs (assistant rows, and every
    // pre-0013 message) while still rejecting two user messages that
    // reuse the same key.
    m.insert(
        MigrationName::from("0013_chat_messages_add_idempotency_key"),
        "ALTER TABLE chat_messages ADD COLUMN idempotency_key TEXT;\n\
         --> statement-breakpoint\n\
         CREATE UNIQUE INDEX idx_chat_messages_idempotency_key \
         ON chat_messages (idempotency_key) WHERE idempotency_key IS NOT NULL;"
            .to_string(),
    );

    // Agent tool loop (feature 003): a `tool_call` row carries `tool_name`,
    // `tool_call_id`, `tool_input` and `tool_source`; its paired
    // `tool_result` row carries `tool_call_id` and `tool_is_error`. All
    // five are nullable — `user`/`assistant`/`system` rows leave them NULL
    // (data-model.md). Bumps HAEX_TRIGGER_VERSION to 6.
    m.insert(
        MigrationName::from("0014_chat_messages_tool_columns"),
        "ALTER TABLE chat_messages ADD COLUMN tool_name TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE chat_messages ADD COLUMN tool_call_id TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE chat_messages ADD COLUMN tool_input TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE chat_messages ADD COLUMN tool_is_error INTEGER;\n\
         --> statement-breakpoint\n\
         ALTER TABLE chat_messages ADD COLUMN tool_source TEXT;"
            .to_string(),
    );

    // Free HuggingFace model discovery (spec 005): additive source and
    // integrity columns on the shared `models` row. `hf_revision` is the
    // commit SHA resolved and used for the install; `hf_revision_ref` is
    // the optional mutable branch/tag tracked for later update checks —
    // both NULL for catalog/imported/provider rows. `file_sha256` is the
    // full-file hash written only after a successful atomic publish;
    // `load_model` recomputes and compares it before every local runtime
    // load (research.md Entscheidung 6). `integrity_status` defaults to
    // `unknown` for every pre-existing row — they predate hashing and have
    // no `file_sha256` to verify against until their next
    // download/update/import. `source_kind` defaults to `provider`; the
    // existing `backfill_tokenizer_repo` idiom in `list_installed_models`
    // gets a `backfill_source_kind` sibling that reclassifies local-provider
    // rows into `catalog`/`imported` from the compiled catalog id list,
    // since a SQL-only migration cannot see that list. Bumps
    // HAEX_TRIGGER_VERSION to 7.
    m.insert(
        MigrationName::from("0015_models_add_huggingface_source"),
        "ALTER TABLE models ADD COLUMN hf_repo TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN hf_filename TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN hf_revision TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN hf_revision_ref TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN file_sha256 TEXT;\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN integrity_status TEXT NOT NULL DEFAULT 'unknown';\n\
         --> statement-breakpoint\n\
         ALTER TABLE models ADD COLUMN source_kind TEXT NOT NULL DEFAULT 'provider';"
            .to_string(),
    );
}
