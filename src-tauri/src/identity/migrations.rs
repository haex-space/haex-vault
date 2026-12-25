//! haex-owned migrations shipped via `MigrationSource`.
//!
//! This file is the ordered `MigrationSource`. The first migrations, whose SQL is written inline,
//! live in `migrations_core_a.rs` and `migrations_core_b.rs`; every later one is a constant of its
//! own `migrations_*.rs` module, registered below in order.
//!
//! Contract: `tauri-commands.md` §"haex-owned data layer". Slices a and b
//! land seven tables: identity (`vault_identity`, `known_devices`) plus the
//! Etappe-2 tables (`providers`, `models`, `chat_threads`, `chat_messages`,
//! `device_downloaded_models_no_sync`) and their supporting indexes.
//!
//! CRDT-tracked tables (no `_no_sync` suffix) get the three metadata
//! columns (`haex_hlc_no_sync`, `haex_column_hlcs_no_sync`,
//! `haex_column_sigs_no_sync`) added by haex-crdt's `CrdtTransformer` at
//! migration time, and the triggers installed by
//! `ensure_triggers_initialized` inside `Database::open`. haex-vault does NOT
//! call `install_crdt` (Etappe-0 finding: the transformer + trigger
//! installer cover every non-`_no_sync` *table* automatically).
//!
//! That automatic coverage stops at the table level. Each trigger bakes
//! its tracked-*column* list in at creation time, and the installer
//! early-returns on a vault whose stored trigger version is already
//! current — so a migration that adds a column to an existing tracked
//! table must bump [`HAEX_TRIGGER_VERSION`] as well, or the new column
//! stays untracked on every already-provisioned vault.
//!
//! `device_downloaded_models_no_sync` has the `_no_sync` suffix on the
//! table name so haex-crdt skips it entirely — downloaded GGUF files are
//! per-installation state (their absolute path lives under this host's
//! `AppLocalData/models/`) and must not sync.

use std::collections::BTreeMap;
use std::sync::Arc;

use haex_crdt::{MigrationName, StaticMigrationSource};

use super::migrations_agent_browser::AGENT_BROWSER_0047;
use super::migrations_agent_files::{AGENT_FILES_0029, AGENT_FOLDER_REACH_0032};
use super::migrations_agent_memberships::AGENT_MEMBERSHIPS_0057;
use super::migrations_agent_memory::AGENT_MEMORY_0069;
use super::migrations_agent_profile_notice::AGENT_PROFILE_NOTICE_0078;
use super::migrations_agent_profiles::{AGENT_PROFILES_0054, AGENT_PROFILE_INDEXES_0055};
use super::migrations_assistant_speakers::ASSISTANT_SPEAKERS_0058;
use super::migrations_assistant_tones::ASSISTANT_TONES_0051;
use super::migrations_browser_clients::BROWSER_CLIENTS_0038;
use super::migrations_chat_attachment_inline::CHAT_ATTACHMENT_INLINE_0067;
use super::migrations_chat_contacts::CHAT_CONTACTS_0049;
use super::migrations_chat_gate::CHAT_GATE_0070;
use super::migrations_chat_gate_answer_order::CHAT_GATE_ANSWER_ORDER_0071;
use super::migrations_chat_gate_decision_revision::CHAT_GATE_DECISION_REVISION_0072;
use super::migrations_chat_ratchet::CHAT_RATCHET_0063;
use super::migrations_chat_record_relays::CHAT_RECORD_RELAYS_0066;
use super::migrations_contacts::{CONTACTS_0033, CONTACTS_PHONE_KNOWN_0034};
use super::migrations_contacts_cards::CONTACTS_CARDS_0043;
use super::migrations_contacts_kept_apart::CONTACTS_KEPT_APART_0079;
use super::migrations_contacts_self::CONTACTS_SELF_0042;
use super::migrations_crdt09;
use super::migrations_default_model::DEFAULT_MODEL_0062;
use super::migrations_diagnostic_log::DIAGNOSTIC_LOG_0068;
use super::migrations_drop_agent_files::DROP_AGENT_FILES_0059;
use super::migrations_drop_agent_grants::DROP_AGENT_GRANTS_0056;
use super::migrations_encrypted_folders::ENCRYPTED_FOLDERS_0030;
use super::migrations_extensions::DEV_EXTENSION_KV_0024;
use super::migrations_extensions::EXTENSIONS_0023;
use super::migrations_extensions::SYNC_PARKING_0025;
use super::migrations_file_shares::FILE_SHARES_0039;
use super::migrations_haex_names::HAEX_NAMES_0065;
use super::migrations_icon_sets::FILE_ICON_SETS_0036;
use super::migrations_link_resume::LINK_RESUME_0073;
use super::migrations_marketplaces::MARKETPLACES_0048;
use super::migrations_mcp_agents::MCP_AGENTS_0045;
use super::migrations_message_history::MESSAGE_HISTORY_0075;
use super::migrations_model_access::MODEL_ACCESS_0037;
use super::migrations_model_checks::MODEL_CHECKS_0074;
use super::migrations_passwords::PASSWORDS_0022;
use super::migrations_passwords_owner::PASSWORDS_OWNER_0027;
use super::migrations_passwords_pass::PASSWORDS_PASS_0061;
use super::migrations_passwords_refs::PASSWORDS_REFS_0026;
use super::migrations_peer_schema::PEER_SCHEMA_0040;
use super::migrations_providers_enabled::{PROVIDERS_DISPLAY_NAME_0081, PROVIDERS_ENABLED_0080};
use super::migrations_selftest::SELFTEST_0076;
use super::migrations_single_column_keys::SINGLE_COLUMN_KEYS_0077;
use super::migrations_storage::{STORAGE_0028, STORAGE_PROTOCOLS_0031};
use super::migrations_sync_rules::SYNC_RULES_0044;
use super::migrations_sync_rules_decrypt::SYNC_RULES_DECRYPT_0046;
use super::migrations_sync_rules_source_kind::SYNC_RULES_SOURCE_KIND_0060;
use super::migrations_sync_rules_source_target::SYNC_RULES_SOURCE_TARGET_0053;
use super::migrations_sync_runs_timing::SYNC_RUNS_TIMING_0064;
use super::migrations_tts_voices::TTS_VOICES_0052;
use super::migrations_voice::VOICE_0050;

/// CRDT trigger-schema version haex-vault installs on open.
///
/// haex-crdt bakes the tracked-column list into each table's
/// `AFTER UPDATE OF <cols>` trigger when the trigger is created, and
/// `ensure_triggers_initialized` skips the rewrite entirely once the
/// vault's stored version is >= the one passed in. A migration that adds
/// a column to a CRDT-tracked table therefore leaves that column
/// untracked on every already-provisioned vault — writes to it neither
/// mark the row dirty nor record a per-column HLC, so the value never
/// reaches another device.
///
/// Bump this whenever a migration alters the column shape of a
/// CRDT-tracked (non-`_no_sync`) table, so `Database::open` recreates
/// the triggers against the migrated schema.
///
/// - 1: `DEFAULT_TRIGGER_VERSION`, migrations 0001-0008.
/// - 2: `0009_models_add_tokenizer_repo` added a column to `models`.
/// - 3: `0010_providers_add_adapter` added a column to `providers`.
/// - 4: `0011_preferences` introduced a new CRDT-tracked table whose
///   `AFTER UPDATE OF <cols>` trigger must be created on every existing
///   vault, not just genesis ones.
/// - 5: `0013_chat_messages_add_idempotency_key` added a column to
///   `chat_messages`.
/// - 6: `0014_chat_messages_tool_columns` added columns to `chat_messages`.
/// - 7: `0015_models_add_huggingface_source` added columns to `models`.
/// - 8: `0016_providers_add_capability` added a column to `providers`.
/// - 9: `0017_chat_messages_add_autonomy_mode` added a column to
///   `chat_messages`.
/// - 10: `0018_models_add_capabilities` added a column to `models`.
/// - 11: `0019_shell_layout` introduced three new CRDT-tracked tables.
/// - 12: `0021_own_device_sync` rebuilt `vault_identity` and introduced four
///   new CRDT-tracked tables.
/// - 13: no migration; haex-crdt's triggers changed (haexmas/haex-crdt#37,
///   #38): BLOB values and keys keep their type, and the update trigger
///   stamps rows written before the HLC existed.
/// - 14: `0022_passwords` (spec 034) introduced twelve new CRDT-tracked tables.
/// - 15: `0023_extensions` (spec 017) introduced nine new CRDT-tracked tables.
/// - 16: `0026_passwords_refs` (spec 036) introduced the CRDT-tracked
///   `haex_passwords_passkey_links`.
/// - 17: `0027_passwords_owner` (spec 038) added `owner` to `haex_passwords_item_details`.
/// - 18: `0028_storage_connections` (spec 038) introduced two new CRDT-tracked tables.
/// - 19: `0029_agent_file_permissions` (spec 044) introduced the CRDT-tracked
///   `agent_file_permissions`.
/// - 20: `0031_storage_protocols` (spec 050) added `protocol`, `host_key` and
///   `host_key_confirmed_at` to `haex_storage_connections`.
/// - 21: `0032_agent_folder_reach` (spec 048) added `reach` to `agent_file_permissions`.
/// - 22: `0033_contacts` (spec 051) added the address book tables.
/// - 23: `0035_chat_messages_tool_origin` (spec 018) added `tool_origin` to `chat_messages`.
/// - 24: `0036_file_icon_sets` (spec 053) added the CRDT-tracked `haex_file_icon_sets`.
/// - 25: `0037_extension_model_access` (spec 055) added the CRDT-tracked `extension_model_order`
///   and `model_job_timeout_ms` to `extension_limits`.
/// - 26: `0038_browser_clients` (spec 049) added the CRDT-tracked `haex_browser_clients`.
/// - 27: `0039_file_shares` (spec 056) added the CRDT-tracked `haex_file_shares`,
///   `haex_file_share_grants` and `haex_file_shares_received`.
/// - 28: `0043_contacts_cards_hash` (spec 060) rebuilt the CRDT-tracked `haex_contacts_cards`
///   with the hash of the signed card as its primary key.
/// - 29: `0045_mcp_agents` (spec 021) added the CRDT-tracked `haex_mcp_agents` and
///   `haex_mcp_agent_grants`.
/// - 30: `0048_marketplaces` (spec 069) added the CRDT-tracked `haex_marketplaces`.
/// - 31: `0049_chat_contacts` (spec 072) added columns to the CRDT-tracked `chat_threads` and the
///   CRDT-tracked `chat_members`, `chat_peer_messages`, `chat_attachments` and `chat_deliveries`.
/// - 32: `0050_voice_conversations` (spec 066) added `origin` to the CRDT-tracked `chat_threads`
///   and the CRDT-tracked `voice_transcript_entries`.
/// - 33: `0051_assistant_tones` (spec 066 FR-045a) added the CRDT-tracked `haex_assistant_tones`.
/// - 34: `0052_tts_voices` (spec 066 FR-049, FR-050) added the CRDT-tracked `haex_tts_voices` and
///   `haex_tts_voices_binaries`.
/// - 35: `0054_agent_profiles` (spec 083) added the CRDT-tracked `haex_agent_profiles`,
///   `haex_agent_profile_grants` and `haex_agent_profile_members`.
/// - 36: `0056_drop_agent_grants` (spec 083) dropped the CRDT-tracked `haex_mcp_agent_grants`.
/// - 37: `0057_agent_memberships` (spec 083 FR-006) changed what a row of the CRDT-tracked
///   `haex_agent_profile_members` means: one row per subject and profile, not one per subject.
/// - 38: `0058_assistant_speakers` (spec 066 FR-016a) added the CRDT-tracked
///   `haex_assistant_speakers`.
/// - 39: `0059_drop_agent_files` (spec 083 FR-033) dropped the CRDT-tracked `agent_file_permissions`.
/// - 40: `0061_passwords_pass` (spec 092) added `kind` to `haex_passwords_item_details` and the
///   CRDT-tracked `haex_passwords_pass_details` and `haex_passwords_pass_barcodes`.
/// - 41: `0062_extension_default_model` (spec 055) dropped the CRDT-tracked `extension_model_order`
///   and added the CRDT-tracked `extension_default_model`.
/// - 42: `0067_chat_attachment_inline` (spec 072 FR-012) added `inline` to the CRDT-tracked
///   `chat_attachments`.
/// - 43: `0069_agent_memory` (spec 097) added the CRDT-tracked `haex_agent_memory_pages` and
///   `memory_toc` and `memory_foreign_at` to the CRDT-tracked `chat_threads`.
/// - 44: haex-crdt's binary comparisons track case-only edits even on columns with a
///   case-insensitive collation. Rebuild the triggers in existing vaults.
/// - 45: `0070_chat_gate` (spec 099) added `request_first_at`, `request_last_at` and
///   `peer_blocked_at` to the CRDT-tracked `chat_threads` and `card` to the CRDT-tracked
///   `haex_contacts_blocked_vaults`.
/// - 46: `0072_chat_gate_decision_revision` added the CRDT-tracked
///   `haex_contacts_gate_decisions` table.
/// - 47: `0074_model_checks` (spec 113) added the CRDT-tracked, device-scoped `model_checks` table.
/// - 48: `0077_single_column_keys` (spec 118) rebuilt seven CRDT-tracked tables with a derived
///   `id` key for haex-crdt 0.6.
/// - 49: `0078_agent_profile_notice` (spec 083 PR N) adds no CRDT-tracked table; the version rises
///   so that a build that still knows an active profile and writes its preference and the
///   `{subject}:{profile}` member rows is refused by the sync handshake (FR-036).
/// - 50: `brain_0000_base` to `brain_0003_page_link_immutability` (haex-brain T066) added the
///   brain's CRDT-tracked tables.
/// - 51: `0080_providers_enabled` and `0081_providers_display_name` (spec 121) added `enabled` and `display_name` to the
///   CRDT-tracked `providers`.
/// - 52: `0082_chat_attachment_share` (spec 125) added `share_id` and `share_device` to the
///   CRDT-tracked `chat_attachments`.
/// - 53: `brain_0008_triggers_allow_sync` and `brain_0009_free_text_position` (haex-brain) let
///   brain's rows from other devices past its own triggers and added `position` to the
///   CRDT-tracked `claim_revision`.
/// - 54: haex-crdt 0.10 changed the update trigger: it signs a value whose type changes and keeps
///   the clocks of a row that had none per column. Rebuild the triggers in existing vaults.
pub const HAEX_TRIGGER_VERSION: i32 = 54;

/// Returns the frozen haex-vault migration set at the pinned haex-crdt revision.
pub fn haex_migration_source() -> Arc<StaticMigrationSource> {
    let mut m: BTreeMap<MigrationName, String> = BTreeMap::new();

    super::migrations_core_a::register(&mut m);
    super::migrations_core_b::register(&mut m);

    m.insert(
        MigrationName::from("0022_passwords"),
        PASSWORDS_0022.to_owned(),
    );
    m.insert(
        MigrationName::from("0023_extensions"),
        EXTENSIONS_0023.to_owned(),
    );
    m.insert(
        MigrationName::from("0025_sync_parking"),
        SYNC_PARKING_0025.to_owned(),
    );
    m.insert(
        MigrationName::from("0024_dev_extension_kv"),
        DEV_EXTENSION_KV_0024.to_owned(),
    );
    m.insert(
        MigrationName::from("0026_passwords_refs"),
        PASSWORDS_REFS_0026.to_owned(),
    );
    m.insert(
        MigrationName::from("0027_passwords_owner"),
        PASSWORDS_OWNER_0027.to_owned(),
    );
    m.insert(
        MigrationName::from("0028_storage_connections"),
        STORAGE_0028.to_owned(),
    );
    m.insert(
        MigrationName::from("0029_agent_file_permissions"),
        AGENT_FILES_0029.to_owned(),
    );
    m.insert(
        MigrationName::from("0030_encrypted_folders"),
        ENCRYPTED_FOLDERS_0030.to_owned(),
    );
    m.insert(
        MigrationName::from("0031_storage_protocols"),
        STORAGE_PROTOCOLS_0031.to_owned(),
    );
    m.insert(
        MigrationName::from("0032_agent_folder_reach"),
        AGENT_FOLDER_REACH_0032.to_owned(),
    );
    m.insert(
        MigrationName::from("0033_contacts"),
        CONTACTS_0033.to_owned(),
    );
    m.insert(
        MigrationName::from("0034_contacts_phone_known"),
        CONTACTS_PHONE_KNOWN_0034.to_owned(),
    );
    // Spec 018 (research R8): the extension a tool call came from, as JSON of `ToolOrigin`, on
    // the `tool_call` row, so the history stays readable after the extension is removed.
    m.insert(
        MigrationName::from("0035_chat_messages_tool_origin"),
        "ALTER TABLE chat_messages ADD COLUMN tool_origin TEXT;".to_string(),
    );
    m.insert(
        MigrationName::from("0036_file_icon_sets"),
        FILE_ICON_SETS_0036.to_owned(),
    );
    m.insert(
        MigrationName::from("0037_extension_model_access"),
        MODEL_ACCESS_0037.to_owned(),
    );
    m.insert(
        MigrationName::from("0038_browser_clients"),
        BROWSER_CLIENTS_0038.to_owned(),
    );
    m.insert(
        MigrationName::from("0039_file_shares"),
        FILE_SHARES_0039.to_owned(),
    );
    m.insert(
        MigrationName::from("0040_device_peer_schema"),
        PEER_SCHEMA_0040.to_owned(),
    );
    // Fixes a bug where accepting a business card without a name wrote the sender's npub into
    // `display_name`, so the list showed the npub forever even after the user filled in name
    // parts (`derived_name` always prefers `display_name`). This data-only migration clears it
    // back to NULL for card contacts, so the list falls back to the name parts.
    m.insert(
        MigrationName::from("0041_contacts_card_display_name"),
        "UPDATE haex_contacts SET display_name = NULL \
         WHERE origin_kind = 'card' AND display_name LIKE 'npub1%';"
            .to_owned(),
    );
    // Spec 060: the own contact, "Ich", and the cards of other vaults keyed by their hash.
    m.insert(
        MigrationName::from("0042_contacts_self"),
        CONTACTS_SELF_0042.to_owned(),
    );
    m.insert(
        MigrationName::from("0043_contacts_cards_hash"),
        CONTACTS_CARDS_0043.to_owned(),
    );
    // Spec 061: sync rules and their state, kept on the device that runs them (ADR 0018).
    m.insert(
        MigrationName::from("0044_sync_rules"),
        SYNC_RULES_0044.to_owned(),
    );
    // Spec 021: external agents registered on this device, their rights and their call log.
    m.insert(
        MigrationName::from("0045_mcp_agents"),
        MCP_AGENTS_0045.to_owned(),
    );
    // Spec 061: consent for storing files of encrypted places decrypted at the other place.
    m.insert(
        MigrationName::from("0046_sync_rules_decrypt"),
        SYNC_RULES_DECRYPT_0046.to_owned(),
    );
    // Spec 065: the key of the agent browser's profile archive, kept on this device.
    m.insert(
        MigrationName::from("0047_agent_browser"),
        AGENT_BROWSER_0047.to_owned(),
    );
    // Spec 069: the marketplaces of a vault, all rows equal; the preset is an ordinary row.
    m.insert(
        MigrationName::from("0048_marketplaces"),
        MARKETPLACES_0048.to_owned(),
    );
    // Spec 072: conversations with contacts and groups beside the agent's, delivered over Nostr.
    m.insert(
        MigrationName::from("0049_chat_contacts"),
        CHAT_CONTACTS_0049.to_owned(),
    );
    // Spec 066: where a conversation started, and the full transcript of spoken conversations.
    m.insert(
        MigrationName::from("0050_voice_conversations"),
        VOICE_0050.to_owned(),
    );
    // Spec 066 FR-045a: the user's own tones for the voice assistant.
    m.insert(
        MigrationName::from("0051_assistant_tones"),
        ASSISTANT_TONES_0051.to_owned(),
    );
    // Spec 066 FR-049, FR-050: the user's own voices and their recordings.
    m.insert(
        MigrationName::from("0052_tts_voices"),
        TTS_VOICES_0052.to_owned(),
    );
    // Spec 075: the two places of a sync rule are source and target; columns and stored values follow.
    m.insert(
        MigrationName::from("0053_sync_rules_source_target"),
        SYNC_RULES_SOURCE_TARGET_0053.to_owned(),
    );
    // Spec 083: agent profiles, the rights of agents kept once per vault.
    m.insert(
        MigrationName::from("0054_agent_profiles"),
        AGENT_PROFILES_0054.to_owned(),
    );
    m.insert(
        MigrationName::from("0055_agent_profile_indexes"),
        AGENT_PROFILE_INDEXES_0055.to_owned(),
    );
    // Spec 083: the per-agent rights table is dropped, nothing reads it any more.
    m.insert(
        MigrationName::from("0056_drop_agent_grants"),
        DROP_AGENT_GRANTS_0056.to_owned(),
    );
    // Spec 083 FR-006: a subject can be a member of several profiles.
    m.insert(
        MigrationName::from("0057_agent_memberships"),
        AGENT_MEMBERSHIPS_0057.to_owned(),
    );
    // Spec 066 FR-016a: the people the voice assistant listens to, by their voice print.
    m.insert(
        MigrationName::from("0058_assistant_speakers"),
        ASSISTANT_SPEAKERS_0058.to_owned(),
    );
    // Spec 083 FR-033: the file and contact permissions of agents are rights of a profile now.
    m.insert(
        MigrationName::from("0059_drop_agent_files"),
        DROP_AGENT_FILES_0059.to_owned(),
    );
    // Spec 074: a sync rule's source is a folder or one file.
    m.insert(
        MigrationName::from("0060_sync_rules_source_kind"),
        SYNC_RULES_SOURCE_KIND_0060.to_owned(),
    );
    // Spec 092: a second entry type, the pass (card or ticket), next to the login.
    m.insert(
        MigrationName::from("0061_passwords_pass"),
        PASSWORDS_PASS_0061.to_owned(),
    );
    // Spec 055: an extension has one default model instead of a rank of models.
    m.insert(
        MigrationName::from("0062_extension_default_model"),
        DEFAULT_MODEL_0062.to_owned(),
    );
    // Spec 095: device sessions of the chat with contacts; only `_no_sync` tables, so
    // HAEX_TRIGGER_VERSION stays.
    m.insert(
        MigrationName::from("0063_chat_ratchet"),
        CHAT_RATCHET_0063.to_owned(),
    );
    // A run of a sync rule notes its phase times, its bytes and the route to another device.
    m.insert(
        MigrationName::from("0064_sync_runs_timing"),
        SYNC_RUNS_TIMING_0064.to_owned(),
    );
    // Spec 054: the app was renamed; the names it stored in a vault follow.
    m.insert(
        MigrationName::from("0065_haex_names"),
        HAEX_NAMES_0065.to_owned(),
    );
    // Spec 095 T013: where the own chat key record was last published; `_no_sync`, so
    // HAEX_TRIGGER_VERSION stays.
    m.insert(
        MigrationName::from("0066_chat_record_relays"),
        CHAT_RECORD_RELAYS_0066.to_owned(),
    );
    // Spec 072 FR-012: a file of a message can be the full text of a long message.
    m.insert(
        MigrationName::from("0067_chat_attachment_inline"),
        CHAT_ATTACHMENT_INLINE_0067.to_owned(),
    );
    // Spec 098: the level of the diagnostic log; `_no_sync`, so HAEX_TRIGGER_VERSION stays.
    m.insert(
        MigrationName::from("0068_diagnostic_log"),
        DIAGNOSTIC_LOG_0068.to_owned(),
    );
    // Spec 097: the pages of the agents' shared memory, and per conversation its table of contents
    // and the mark of foreign content.
    m.insert(
        MigrationName::from("0069_agent_memory"),
        AGENT_MEMORY_0069.to_owned(),
    );
    // Spec 099: requests without messages, blocks with the stranger's card, answers to send.
    m.insert(
        MigrationName::from("0070_chat_gate"),
        CHAT_GATE_0070.to_owned(),
    );
    m.insert(
        MigrationName::from("0071_chat_gate_answer_order"),
        CHAT_GATE_ANSWER_ORDER_0071.to_owned(),
    );
    m.insert(
        MigrationName::from("0072_chat_gate_decision_revision"),
        CHAT_GATE_DECISION_REVISION_0072.to_owned(),
    );
    // Spec 106: continuing a link after a break (device-local tables only).
    m.insert(
        MigrationName::from("0073_link_resume"),
        LINK_RESUME_0073.to_owned(),
    );
    // Spec 113: what the checks of a local model's output format found, per device.
    m.insert(
        MigrationName::from("0074_model_checks"),
        MODEL_CHECKS_0074.to_owned(),
    );
    // Spec 117: the toasts this device showed (device-local table only).
    m.insert(
        MigrationName::from("0075_message_history"),
        MESSAGE_HISTORY_0075.to_owned(),
    );
    // Spec 111: the state, the runs and the results of the device self-test (device-local only).
    m.insert(
        MigrationName::from("0076_selftest"),
        SELFTEST_0076.to_owned(),
    );
    // Spec 118: one derived key column per synced table, for haex-crdt 0.6.
    m.insert(
        MigrationName::from("0077_single_column_keys"),
        SINGLE_COLUMN_KEYS_0077.to_owned(),
    );
    // Spec 083 PR N: the one-time notice of the update to one profile each (device-local table only).
    m.insert(
        MigrationName::from("0078_agent_profile_notice"),
        AGENT_PROFILE_NOTICE_0078.to_owned(),
    );
    // Spec 119: the pairs of contacts kept apart (device-local table only).
    m.insert(
        MigrationName::from("0079_contacts_kept_apart"),
        CONTACTS_KEPT_APART_0079.to_owned(),
    );
    // Spec 121 FR-013, FR-014: a provider can be switched off and carry its own name.
    m.insert(
        MigrationName::from("0080_providers_enabled"),
        PROVIDERS_ENABLED_0080.to_owned(),
    );
    m.insert(
        MigrationName::from("0081_providers_display_name"),
        PROVIDERS_DISPLAY_NAME_0081.to_owned(),
    );
    super::migrations_large_files::register(&mut m);
    migrations_crdt09::register(&mut m);
    // haex-brain T066: the brain's numbered schema files, named `brain_*` so they follow every
    // vault migration in brain's order.
    crate::brain::migration::register(&mut m);

    Arc::new(StaticMigrationSource(m))
}
