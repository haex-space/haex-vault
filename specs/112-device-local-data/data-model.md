# Data model: Manage the data that stays on a device

Nothing is stored: the model is the registry (code) and what the commands return.

## Kind

| Field     | Meaning                                                                                                     |
| --------- | ----------------------------------------------------------------------------------------------------------- |
| `id`      | Stable string used by commands: `diagnostic-log`, `extension-data:<id>`; built-in ids also select i18n keys |
| `scope`   | `vault` (this vault on this device) or `shared` (every vault of this device)                                |
| `class`   | `clearable`, `atOwnRisk` (extension data not declared safe, R6) or `protected`                              |
| `sources` | The tables and the `LocalFolder`s it holds; every source belongs to exactly one kind                        |
| `bytes`   | Size now (R8)                                                                                               |
| `busy`    | Whether the owner says it is in use (clearable and at own risk only)                                        |

Texts are not fields. Built-in kinds use `localData.kind.<id>.name`, `.purpose`, `.loss` (clearable) or `.reason`
(protected). Runtime extension kinds share `localData.kind.extension-cache.name`, `.purpose`, `.loss` and
`localData.kind.extension-data.name`, `.purpose`, `.warning`; the name is interpolated from the extension's display name,
or its id when the extension was removed.

## Deletion report

`{ kindId, freedBytes, compacted: bool, left: [{ what, why }], needsBytes?: number, measurementError?: string }`.
`freedBytes` counts measured bytes actually released; `measurementError` says when a post-delete size could not be
read, without changing the completed deletion into a command error. `left` is empty on success.
`compacted` is true only when `VACUUM` and the WAL checkpoint finish. If `VACUUM` is skipped for want of space,
`needsBytes` says how much; if checkpoint retries remain busy, `left` explains that old pages may remain in `-wal` and
that the person should close other readers and retry compaction.

## First classification

The authoritative list is `src-tauri/src/local_data/registry.rs`; later specs added kinds and tables there
(`message-history` of spec 117, `self-test-state`, `brain` of haex-brain, `crdt-state`), and since spec 118 the kind
`sync-state` holds the crate's held
groups, held rows and origin progress (`haex_crdt_*`).

From the migrations; the list is re-read from a migrated vault by the test of research R2. **P** protected, **C** clearable.
**R** at own risk (R6): deletable one extension at a time after a warning the person acknowledges, never by "delete
everything". A protected line with "owner" in the reason is protected until its owning spec says what a person loses (R3).

| Kind (`id`)             | Class | Tables and folders                                                                                                                                                    | Reason, or the loss                                                                                             |
| ----------------------- | ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `diagnostic-log`        | C     | `<vault>/logs/haex.log*`                                                                                                                                              | The log is gone; the sink starts a new file (spec 098)                                                          |
| `self-test` (spec 111)  | C     | its own tables and `SelfTestReports` (`<vault>/selftest/`) (spec 111 R18)                                                                                             | Results and saved reports are gone (spec 111)                                                                   |
| `extension-cache:<id>`  | C     | the `_no_sync` tables of one extension that its verified signed manifest lists in `localData.clearable`                                                               | The author declared that the extension makes this data again when needed; the extension is restarted            |
| `extension-data:<id>`   | R     | every other `_no_sync` table of one installed extension, or of one removed extension whose data was kept, by prefix                                                   | May hold keys or data that exist only on this device; the extension may lose data or stop working               |
| `extension-logs`        | C     | `extension_logs_no_sync`                                                                                                                                              | The logs of the extensions are gone                                                                             |
| `agent-log`             | C     | `haex_mcp_agent_log_no_sync`                                                                                                                                          | The record of what agents did on this device is gone                                                            |
| `dev-extensions`        | C     | `dev_extensions_no_sync`, `dev_extension_kv_no_sync`, `dev_extension_permissions_no_sync`                                                                             | Development versions of extensions are unloaded                                                                 |
| `sync-history`          | C     | `haex_sync_runs_no_sync`, `haex_sync_run_items_no_sync`                                                                                                               | The history of the runs of the sync rules is gone                                                               |
| `window-session`        | C     | `wm_sessions_no_sync`                                                                                                                                                 | The windows are not restored at the next start                                                                  |
| `chat-files-cache`      | P     | `chat_attachment_files_no_sync`, `chat_blobs_no_sync`, `chat_group_parts_no_sync`                                                                                     | Keep protected until the owning spec confirms originals are kept elsewhere                                      |
| `models` (shared)       | C     | `<AppLocalData>/models/`                                                                                                                                              | Downloaded models must be downloaded again; imported GGUF files must be re-imported; other vaults lose them too |
| `cache` (shared)        | C     | thumbnails, notification icons, regenerable scratch (including `SelfTestScratch`) and log snapshot under the cache folder; excludes the next two rows                 | These files are made again when needed; other vaults lose them too                                              |
| `pending-attachments`   | P     | `pasted-attachments` under the cache folder                                                                                                                           | Unsent pasted attachments are lost                                                                              |
| `pending-shared-files`  | P     | `shared-files` under the cache folder                                                                                                                                 | Files pending in Android's share window are lost                                                                |
| `device-keys`           | P     | `device_keys_no_sync`, `vault_content_keys_no_sync`, `vault_identity_secret_no_sync`, `link_join_resume_no_sync`                                                      | Deleting a key makes the vault or this device's identity unusable                                               |
| `chat-ratchet`          | P     | `chat_ratchet_account_no_sync`, `_peers_`, `_sessions_`, `chat_key_records_no_sync`, `chat_wraps_seen_no_sync`                                                        | Deleting it breaks the encryption of the chat and re-admits old messages                                        |
| `chat-delivery`         | P     | `chat_outbox_no_sync`, `chat_outbox_sealed_no_sync`, `chat_relay_cursors_no_sync`                                                                                     | Unsent messages would be lost, and the cursors give repeated downloads                                          |
| `chat-gate`             | P     | `chat_gate_notices_no_sync`, `chat_gate_received_answers_no_sync`, `chat_gate_answer_sequences_no_sync`                                                               | owner: part of the contact gate (spec 099), to confirm                                                          |
| `migration-journals`    | P     | `extension_migrations_applied_no_sync`, `extension_purges_applied_no_sync`, `haex_maintenance_no_sync`, `haex_app_migrations_no_sync`, `haex_crdt_migrations_no_sync` | They say what ran; deleting them reruns steps or lets an older build open a newer file                          |
| `sync-state`            | P     | `haex_crdt_held_groups_no_sync`, `haex_crdt_held_rows_no_sync`, `haex_crdt_origin_progress_no_sync`                                                                   | Deleting forces full resyncs and loses data received but not yet applied                                        |
| `sync-rules`            | P     | `haex_sync_rules_no_sync`, `haex_sync_rule_files_no_sync`, `haex_sync_rule_pending_no_sync`                                                                           | owner: the rules are a person's own set-up (ADR 0018), to confirm                                               |
| `device-settings`       | P     | `haex_diagnostic_log_no_sync` (the level), `device_presence_no_sync`, `haex_file_device_access_no_sync`                                                               | Settings of this device, not data                                                                               |
| `contacts-link`         | P     | `haex_contacts_phone_known_no_sync`, `pending_links_no_sync`                                                                                                          | owner: says which raw contact on the phone belongs to which contact                                             |
| `encrypted-folders`     | P     | `encrypted_folder_entries_no_sync`, `encrypted_folder_heads_no_sync`                                                                                                  | They hold wrapped keys of the folders (ADR 0013)                                                                |
| `agent-browser`         | P     | `haex_agent_browser_no_sync`                                                                                                                                          | owner: holds the archive key of the agent's browser (spec 090s), to confirm                                     |
| `storage-tests`         | P     | `storage_tests_no_sync`                                                                                                                                               | owner: state of the storage connection tests (spec 052), to confirm                                             |
| `agent-host` (spec 114) | P     | `<AppLocalData>/agent-host/` (`host.db`)                                                                                                                              | Deleting it forgets the nonces of commands still valid, which could then run again (spec 114 R5)                |
| `installation`          | P     | `<AppLocalData>/installation id`                                                                                                                                      | It identifies this device to its own vaults                                                                     |
| `other-files`           | P     | everything in the managed folders that no variant of `LocalFolder` names                                                                                              | Not classified; shown so the sizes add up and nothing unknown is deleted                                        |

The vault file itself (`vault.db` and its SQLite `-wal`/`-shm` sidecars) is not a kind and not deletable here (spec assumption).

## Rules

- A table is in exactly one kind; an extension's `_no_sync` tables are matched by prefix (R6), unless the table is in the
  core list. Those the verified signed manifest lists in `localData.clearable` belong to `extension-cache:<id>`, every
  other one to `extension-data:<id>`; an absent, unreadable or unverified declaration lists nothing. Retained data from a
  removed extension remains listed until purged.
- An `atOwnRisk` kind is deleted only by `local_data_clear` with `acknowledgeRisk: true`; without it the command refuses
  with `NeedsAcknowledgement{kind}`, and `local_data_clear_all` never deletes it.
- A kind with no rows and no non-empty files is listed with its allocated size and offers no deletion. Allocated SQLite
  root-page bytes do not make an empty kind clearable.
- Only `clearable` and `atOwnRisk` kinds with rows or non-empty files are returned with `canClear: true`; the backend
  checks the class again on every command (R7).
