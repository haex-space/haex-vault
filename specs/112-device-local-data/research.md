# Research: Manage the data that stays on a device

Decisions of the plan, with what they rest on. Checked against the code on 2026-12-05.

## R1. What "stays on the device" means in code

**Decision**: A table is device-local when its name ends in `_no_sync`. A folder is device-local when it lies in the
vault's own folder, in `<AppLocalData>/models/` or in the app's cache folder. Nothing else is device-local.

**Rationale**: The suffix is the whole rule in the code that decides what syncs (`sync/replica.rs` filters
`!ends_with("_no_sync")`, `sync/inbound_park.rs`, `extensions/sql/migrate_rules.rs`), and ADR 0001 names it. The grep of
`CREATE TABLE … _no_sync` in `src-tauri/src/identity/` gives 45 names, but two are historical: one table was dropped
(ADR 0001) and another was renamed in migration 0065. So the registry list is read from a migrated vault, not from a
grep (the test of R2 does exactly that).

**Alternatives**: A per-table flag in a new column or table: needs a migration and says nothing about folders. Rejected.

## R2. The guarantee that no table slips through (FR-007, SC-001)

**Decision**: `registry.rs` is a `const` list of `(table, kind)` pairs. A test opens a fully migrated vault, reads
`sqlite_master`, takes every table that ends in `_no_sync`, and fails when one is neither in the list nor an
extension-owned table (R6). The failure names the table and the file to edit. A second test fails for a registry entry
whose table does not exist (a rename left a stale line).

**Rationale**: It is the same shape as the checks the repository already runs (`check:storage`, the contract test of the
bridge methods): a list in code, a test that compares it with the truth. It runs in `cargo test`, so CI needs no new job.
The test builds that vault with the migration runner of `identity/` (the helpers of `src-tauri/tests/` are private to
those integration tests). A migrated vault is the truth because tables created by a migration are exactly what a user's file holds.

**Folders** get the same guarantee from `LocalFolder` (`folders.rs`), the only place that resolves app data and cache
directories. An exhaustive match ensures each variant has a kind. A CI script also rejects new calls to Tauri's
`app_cache_dir()`, `app_local_data_dir()` and `app_data_dir()` path resolvers outside `folders.rs` and a short allowlist of
callers that only enumerate roots; this catches a new folder producer before it can bypass the registry. Existing callers
of `app_cache_dir()` (thumbnails, pasted attachments, notification icons, shared-files scratch, the log snapshot of the
Android share, the extension file scratch) move to it. What lies in the folders but in no variant is listed as the kind
**other files** (protected, so nothing unknown is deleted), which also makes sizes add up (SC-005) and shows a person what
the app did not classify.

## R3. The default is protected

**Decision**: A kind is clearable only when it meets three tests: the app works unchanged after the deletion, the loss can
be said in one plain sentence, and it holds no key, no protocol state and no journal. Everything else is protected, with a
reason. The classification of today's tables is in [data-model.md](data-model.md); the tables whose owner has not said
what a person would lose start protected and are moved by a one-line change when that is written.

**Rationale**: FR-002 names keys, migration journals and the chat's ratchet state. The same logic covers the replay
guard of the chat (`chat_wraps_seen_no_sync`: clearing it makes old messages acceptable again), the parked inbound groups
(`sync_parked_groups_no_sync`: data received but not yet applied), the progress of the sync (clearing it forces full
resyncs), and the marker against running an older build on a newer file. A protected kind that could have been clearable
costs a person a missing button; a clearable kind that should have been protected costs them their data or their
encryption. The registry makes the first cheap to fix.

## R4. How a deletion leaves nothing readable (FR-004, SC-003)

**Decision**: For the tables of a kind: `BEGIN IMMEDIATE`, `DELETE FROM` each table, `COMMIT`, on the raw connection
(`Database::with_connection`, as `storage/maintenance.rs` does), because a PRAGMA and a `VACUUM` cannot run inside the
CRDT transaction. An exclusive per-kind write barrier is acquired before the folder rename and held through row deletion,
folder removal, `VACUUM`, checkpoint and recovery. Every owner must use that barrier for writes to the kind's tables and
files; startup recovery runs before those writers are enabled. Then run `VACUUM` and read the `busy` column from
`PRAGMA wal_checkpoint(TRUNCATE)`. Retry the checkpoint up to three times with a short backoff; if it remains busy, report
the deletion as incomplete, say old pages may remain in `-wal`, and ask the person to close other readers and retry
compaction. `compacted` is true only after both VACUUM and checkpoint complete. `secure_delete` is already on for every
open vault (`storage/maintenance.rs` step 1), so deleted content is overwritten in the page, not only unlinked.

**Rationale**: `secure_delete` alone zeroes content but leaves the file as large as before and keeps b-tree remnants;
`VACUUM` rewrites the file and returns the space, and the WAL checkpoint removes the old pages from the `-wal` file. This
is the sequence spec 022 already uses for the same promise. The vault file is encrypted, so "readable" means readable
with the key, which is what a copy of the file on another device has.

**Free space**: `VACUUM` writes a temporary copy, so it needs up to the file's size free. Before it, the code asks for the
free space of the vault's volume (the helper `free_space` of `files/transfer/sync_copy.rs`). When there is not enough, the
rows are still deleted (and zeroed by `secure_delete`), the `VACUUM` is skipped, and the report says that the file did
not shrink and how much room it needs (edge case of the spec). The file is never left damaged: `VACUUM` is atomic.

**Interruption (SC-006)**: The transaction is atomic, so tables are deleted or whole. A kind that is both a table and a
folder runs in this order while holding the per-kind write barrier: rename the folder to `<name>.deleting` (atomic on one
volume), run the transaction, remove `.deleting`, compact and checkpoint; when the transaction fails, rename back. On
start, recovery runs before any owner can write: it removes `.deleting` when the kind has no rows left and renames it back
when rows remain. No writes to that kind are allowed between commit and recovery, so rows cannot reappear and resurrect
the folder. If recovery ever sees rows after a committed deletion, it keeps the folder hidden as `.deleting`, blocks the
kind's writers and reports incomplete recovery instead of restoring old files as live.

**Alternatives**: Dropping and re-creating tables: the schema belongs to the migrations, and an extension's tables belong to
its manifest. Rejected. Truncating via `DELETE` without `VACUUM`: fails "no deleted data in unused pages" and frees no
space. Rejected.

## R5. In use (FR-005, US2 scenario 5)

**Decision**: Each clearable kind has an optional `busy()` answered by its owner; `local_data_clear` refuses with the
reason when it is true and never waits (a person can try again). The first answers: models (a download or import is
running, or a model is active in a chat session; active models are refused until the session releases them), thumbnails
and regenerable caches (deleting a cache file under a reader is harmless: the reader falls back to making it again), the
diagnostic log (the sink is told to truncate its own file, so no `busy`), development extensions (unloaded first, then the
rows). Pasted attachments and pending Android shares are protected kinds, not regenerable cache data.

**Rationale**: Waiting inside a command hides a hang in the page; refusing with a reason is honest and testable.

## R6. Extensions own device-local tables too

**Decision** (revised 2026-12-15 by the operator, spec clarification of that day): An extension may own `_no_sync`
tables (the prefix `<public key>__<name>__`, `extensions/ids.rs`). They fall into at most two kinds per extension, scope
vault, for installed extensions and for removed extensions whose data was kept:

- `extension-cache:<extension id>`, class clearable: the tables the extension's verified signed manifest lists in
  `localData.clearable` (table names as the extension writes them, without the prefix, each ending in `_no_sync`). A name
  that is not one of the extension's `_no_sync` tables is ignored; a field of the wrong type counts as absent, as every
  optional manifest field does (`extensions/bundle/manifest.rs`). The confirmation says the author declared that the
  extension makes this data again when it needs it.
- `extension-data:<extension id>`, class at own risk (`atOwnRisk`): every other `_no_sync` table of the extension. The
  person deletes it one extension at a time, after a warning they acknowledge (FR-015); `local_data_clear` refuses it
  without `acknowledgeRisk: true`, `local_data_clear_all` never deletes it, and the catalog action stays in scope
  `guardrails`, so no agent reaches it.

Without a verified manifest (a removed extension whose data was kept, a manifest that cannot be read) there is no
declaration, so every table is in `extension-data:<id>`. When removed data is retained, the kinds stay listed until
`purge_kept_data` runs, using the saved display name or the id. Before either kind is deleted, the extension's windows and
backend are stopped, as disabling it does; it starts again with what is left. Only its `_no_sync` tables are touched,
never its synced tables. The size is read as `extensions/registry/list.rs::data_bytes` already does (`dbstat` by prefix),
restricted to the suffix and split by the declaration.

**Rationale**: Only the author knows which tables are a cache the extension rebuilds and which hold keys, protocol state
or data that exists only on this device, so the author's declaration decides what is deleted without more ado. But the
data is on the person's device, and the operator ruled that the person must be able to delete all of it: the third class
keeps that possible while the warning, the acknowledgement, the exclusion from "delete everything" and the refusal of
agents keep it from happening by routine or by accident. The signature matters because an unsigned declaration would let
anyone who can change the bundle turn irreplaceable data into "safe to delete".

**Alternatives**: Clearing all extension data by default: rejected because the owner may keep irreplaceable local state.
Protected unless the manifest opts in (the first version of this decision): rejected by the operator on 2026-12-15, because
it locks the person out of data on their own device. One flag for the whole extension instead of a list of tables:
rejected because one extension often holds a rebuildable cache next to keys, and a flag would force the author to call
both safe or neither. The core protected kinds (FR-002) do not get the third class: deleting them breaks the vault or its
encryption for every extension at once, not one extension's own data.

## R7. The commands are guardrails and the only route

**Decision**: Three Tauri commands and one catalog action. The command takes a kind id, looks it up in the registry and
refuses when the class is protected, or at own risk without the person's acknowledgement (R6), before any code of the
deletion runs. There is no command that takes a table name or
a path. The catalog action `settings.localData.clear` has scope `guardrails`, so it is not in `set_agent_actions` and no
agent can call it (as `settings.diagnostics.logLevel.set`, spec 098).

**Rationale**: FR-006 says "whichever way it comes". The routes that exist are: the page's commands, the catalog, the
bridge of an extension and an agent's tools. The bridge cannot reach core tables (ADR 0008, the authorizer); agents never
get the action; and the commands accept only a kind id. Purpose-specific flows that remove device-local rows for their own
reason (resetting one chat session, removing a device, deleting the vault) are not "deleting a kind" and stay as they are:
they keep their own consistency rules. SC-004's "every route the app offers" is tested as: the page's commands, the catalog
action with an agent caller, and an extension's SQL against a protected table.

## R8. Sizes (FR-009, SC-005)

**Decision**: A table's size is `SUM(pgsize)` of `dbstat` for the table and its indexes. A folder's size is the sum of the
sizes of its files, walked in a blocking task. The total is the sum of the kinds, including **other files**; it is not the
size of the vault file. The page shows the vault file's own size once, apart, marked as not part of the total.

**Rationale**: `dbstat` is built into the SQLite the app links (`extensions/registry/list.rs` relies on it). The sizes add up
because every byte is in exactly one kind or in the remainder. Free pages inside the file belong to no table and are
shown as "free space in the vault file", which is what the compaction returns.

## R9. The page and the language

**Decision**: A page of the general settings, not behind developer mode (spec assumption). Texts (kind names, what it is
for, the loss, the reason of a protected kind) are i18n keys named by the kind id, in the files of the other settings
texts (`en`, `de`); the backend returns ids and numbers, never prose. The confirmation shows the loss text of the kind and,
for a shared kind, the fixed sentence that the other vaults of this device lose it too (FR-013).

**Alternatives**: Texts from the backend: the backend has no locale. Rejected.

## R10. Shared kinds

**Decision**: Scope `shared` kinds are the folders that every vault of the installation uses: `<AppLocalData>/models/`
(downloaded models) and the cache folder (thumbnails, pasted attachments, notification icons, scratch). They are listed
from whichever vault is open (spec FR-013). A shared kind's deletion carries `scope: shared` in the report so the page
words the confirmation.

**Rationale**: They are not in any vault file, so another vault open elsewhere cannot be told; the warning is the
protection. `<AppLocalData>/installation id` is device-wide and protected (it identifies this device to its own vaults).

## R11. The callers of the data folders (task T005)

Inventory of every direct call of `app_cache_dir()`, `app_local_data_dir()` and `app_data_dir()` in `src-tauri/src` before
T005, what the place stores, and where it went. `scripts/check-local-data-folders.ts` keeps the list closed.

| Place                                                                          | What it stores                                                  | After T005                                                                                    |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `chat/pasted_attachments.rs`                                                   | pasted files not sent yet                                       | `LocalFolder::PastedAttachments.in_cache`                                                     |
| `shared_files.rs`                                                              | files waiting in Android's share window                         | `LocalFolder::SharedFilesScratch.in_cache`                                                    |
| `files/state.rs`                                                               | thumbnails of files                                             | `LocalFolder::Thumbnails.in_cache`                                                            |
| `notifications/system.rs`                                                      | icons of notifications                                          | `LocalFolder::NotificationIcons.in_cache`                                                     |
| `extensions/fs/mod.rs`                                                         | files an extension's dialog hands over                          | `LocalFolder::ExtensionFileScratch.in_cache`                                                  |
| `diagnostic_log/commands.rs`                                                   | the copy of the log for the share sheet                         | `LocalFolder::LogSnapshot.in_cache`                                                           |
| `device/commands.rs`, `storage/wm_session_commands.rs`, `chat/peer/service.rs` | the installation id (read, or made on first use)                | `local_data::folders::installation_id_file`, the file of `LocalFolder::InstallationId`        |
| `contacts/commands/phone.rs`                                                   | the list of vaults that sync phone contacts (`VAULTS_FILE`)     | `instances::paths::get_app_local_data`; **other files** (protected), not named by a variant   |
| `chat/peer/service.rs` (chat file store)                                       | received chat attachments, per vault (`VaultPaths::chat_files`) | `instances::paths::get_app_local_data`; in the vault's folder, so **other files** (protected) |
| `instances/paths.rs`                                                           | the one resolver of `<AppLocalData>`: vaults, models, the id    | stays; the allowlist names it                                                                 |
| `platform_probe.rs`, `files/picked.rs`, `files/local/places.rs`                | scratch of the probe; lists of roots a path may lie in          | stay; they do not store anything of ours (allowlist)                                          |

The vault's folder holds more than the variants name: chat files, the agent browser profile, the folders of the CLI tools
and the home of every delegate. They are all **other files** until a later change gives one of them a variant; that is the
fallback of R10 and keeps them protected.

## Open points for tasks

- Confirm with each owning spec what a person loses when a protected-by-default kind is cleared (sync rules, the
  address-book link of the phone, pending links, chat-file originals); each answer moves a line of the registry.
- Spec 111's own tables and folders get kinds in the plan of 111, using this registry (its first user).

### Answers (T043, read from the code on 2026-12-09)

| Kind               | What the rows are                                                                                                                                               | What deleting them costs                                                                                                                                                                                                   | Decision                                                                                          |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `chat-files-cache` | Download state per attachment, the sender's delete credentials for uploaded blobs (`chat_blobs_no_sync`). The file bytes are in the encrypted folder, not here. | State: files are fetched again from the synced attachment row; large ones wait for the person. Blob rows: the credentials that delete uploaded files from the server are lost for good, so those files stay on the server. | Protected; the reason names the delete credentials. Not a cache, so not offered.                  |
| `chat-gate`        | Queued answers (empty after every pump), the per-peer answer counter, the last answer seen per peer device.                                                     | Decisions live in synced tables. The counter restarts at 1 and the last-seen record is gone, so an old or repeated answer is no longer recognised and could undo a newer decision against a peer without a revision stamp. | Protected; the reason says old answers could undo newer decisions.                                |
| `sync-rules`       | The person's own rules (places, direction, interval); the Stand per file and the pending deletions hang off them and go with them (cascade).                    | Every rule is gone and must be set up again (ADR 0018: not recovered from another device). Deleting only the Stand would be a first run next time, and deletions since the last run would not be seen.                     | Protected; the reason says every rule is lost. Offering "reset the Stand only" is a later option. |
| `contacts-link`    | Which raw contact of the phone belongs to which contact here; links in progress (purged after 24 h).                                                            | A contact removed here can be imported again from the phone, possibly twice; a link in progress cannot be finished and the person starts again with a new code.                                                            | Protected; the reason names both.                                                                 |
| `agent-browser`    | One row per device: the path of the browser the person chose. No key.                                                                                           | The chosen path is forgotten and the app searches the usual places; a browser in an unusual place is not found until the person picks it again.                                                                            | Safe to offer. Moves to clearable in a follow-up (it changes the tests that use it as protected). |
| `storage-tests`    | The last connection-test result per storage on this device.                                                                                                     | The "last test" line in the storage list is empty until the next test. Connections, credentials and host keys are synced and unaffected; nothing gates the use of a storage on a test result.                              | Safe to offer. Moves to clearable in the same follow-up.                                          |
