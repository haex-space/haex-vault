# Research: Manage the data that stays on a device

Decisions of the plan, with what they rest on. Checked against the code on 2026-12-05.

## R1. What "stays on the device" means in code

**Decision**: A table is device-local when its name ends in `_no_sync`. A folder is device-local when it lies in the
vault's own folder, in `<AppLocalData>/models/` or in the app's cache folder. Nothing else is device-local.

**Rationale**: The suffix is the whole rule in the code that decides what syncs (`sync/replica.rs` filters
`!ends_with("_no_sync")`, `sync/inbound_park.rs`, `extensions/sql/migrate_rules.rs`), and ADR 0001 names it. The grep of
`CREATE TABLE … _no_sync` in `src-tauri/src/identity/` gives 45 names, but two are history: `device_downloaded_models_no_sync`
was dropped (ADR 0001) and `holzi_maintenance_no_sync` is `haex_maintenance_no_sync` since migration 0065. So the list
the registry starts from is read from a migrated vault, not from a grep (the test of R2 does exactly that).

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

**Folders** get the same guarantee by construction: every folder the app keeps is a variant of `LocalFolder`
(`folders.rs`), the only place that resolves it, and `LocalFolder` is matched exhaustively when it is given a kind, so a new
variant does not compile without one. The existing callers of `app_cache_dir()` (thumbnails, pasted attachments,
notification icons, shared-files scratch, the log snapshot of the Android share, the extension file scratch) move to it.
What lies in the folders but in no variant is listed as the kind **other files** (protected, so nothing unknown is
deleted), which also makes the sizes add up (SC-005) and shows a person what the app did not classify.

**Alternatives**: A scan of the source for `app_cache_dir`: fragile, passes when a path is built another way. Rejected.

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
CRDT transaction. Then `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)`. `secure_delete` is already on for every open
vault (`storage/maintenance.rs` step 1), so deleted content is overwritten in the page, not only unlinked.

**Rationale**: `secure_delete` alone zeroes content but leaves the file as large as before and keeps b-tree remnants;
`VACUUM` rewrites the file and returns the space, and the WAL checkpoint removes the old pages from the `-wal` file. This
is the sequence spec 022 already uses for the same promise. The vault file is encrypted, so "readable" means readable
with the key, which is what a copy of the file on another device has.

**Free space**: `VACUUM` writes a temporary copy, so it needs up to the file's size free. Before it, the code asks for the
free space of the vault's volume (the helper `free_space` of `files/transfer/sync_copy.rs`). When there is not enough, the
rows are still deleted (and zeroed by `secure_delete`), the `VACUUM` is skipped, and the report says that the file did
not shrink and how much room it needs (edge case of the spec). The file is never left damaged: `VACUUM` is atomic.

**Interruption (SC-006)**: The transaction is atomic, so tables are deleted or whole. A kind that is both (a table and a
folder) runs in this order: rename the folder to `<name>.deleting` (atomic on one volume), run the transaction, remove
`.deleting`; when the transaction fails, rename back. On start, `local_data` removes every `.deleting` folder whose kind
has no rows left and renames back those whose kind still has rows. A crash between the steps therefore ends in one of the
two states at the next open.

**Alternatives**: Dropping and re-creating tables: the schema belongs to the migrations, and an extension's tables belong to
its manifest. Rejected. Truncating via `DELETE` without `VACUUM`: fails "no deleted data in unused pages" and frees no
space. Rejected.

## R5. In use (FR-005, US2 scenario 5)

**Decision**: Each clearable kind has an optional `busy()` answered by its owner; `local_data_clear` refuses with the
reason when it is true and never waits (a person can try again). The first answers: models (a download or an import is
running, from `model_jobs`/the download registry), thumbnails and caches (no answer, deleting a cache file under a reader
is harmless: the reader falls back to making it again), the diagnostic log (the sink is told to truncate its own file, so
no `busy`), development extensions (unloaded first, then the rows).

**Rationale**: Waiting inside a command hides a hang in the page; refusing with a reason is honest and testable.

## R6. Extensions own device-local tables too

**Decision**: An extension may own `_no_sync` tables (the prefix `<public key>__<name>__`, `extensions/ids.rs`). Each
installed extension that has any is one kind, `extension-data:<extension id>`, scope vault, **clearable**. Its rows are
deleted; its tables and its synced tables stay. The confirmation says that the extension starts as if new for the data it
keeps only on this device. The size is read as `extensions/registry/list.rs::data_bytes` already does (`dbstat` by prefix),
restricted to the suffix.

**Rationale**: The spec asks for the self-test results to be the first clearable kind, and those live in the test
extension's own tables (spec 111: extensions can own `_no_sync` tables). The same holds for any extension, which is what
the operator asked for in spec 111 ("any extension may deliver suites"). Emptying a table does not break the extension: it
must already cope with the state after a fresh install.

**Alternatives**: Protect extension data: it makes the self-test results undeletable, against FR-008. Let an extension
declare which tables are clearable: a manifest change for a rule that is the same for all. Rejected.

## R7. The commands are guardrails and the only route

**Decision**: Three Tauri commands and one catalog action. The command takes a kind id, looks it up in the registry and
refuses when the class is protected, before any code of the deletion runs. There is no command that takes a table name or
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

## Open points for tasks

- Confirm with each owning spec what a person loses when a protected-by-default kind is cleared (sync rules, the
  address-book link of the phone, pending links, chat-file originals); each answer moves a line of the registry.
- Spec 111's own tables and folders get kinds in the plan of 111, using this registry (its first user).
