//! The version of the triggers that haex-crdt builds for the synced tables, with its history.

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
/// - 54, 55: haex-crdt 0.10 and 0.11 changed the update trigger (what it signs, and the clock a
///   value is signed over). Rebuild the triggers in existing vaults.
/// - 56: `brain_0010_disagreements` to `brain_0013_disagreement_model_record` (haex-brain) added the
///   CRDT-tracked tables of disagreements, the user's positions and the outputs of models.
/// - 57: `0088_backend_limits` (spec 129) added the CRDT-tracked `extension_backend_limits` table.
/// - 58: `brain_0015_page_name_and_trash` (haex-brain) added the CRDT-tracked `page_name` and
///   `page_trash` tables.
pub const HAEX_TRIGGER_VERSION: i32 = 58;
