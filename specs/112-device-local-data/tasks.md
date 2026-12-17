# Tasks: Manage the data that stays on a device

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/local-data-commands.md](contracts/local-data-commands.md), [quickstart.md](quickstart.md)

**Where**: all in this repository (haex-vault). Paths are relative to the repository root.

**Tests**: required (the constitution asks for tests with a behavior change). Written first and seen to fail. Rust tests
live in `*_tests.rs` files next to the module, never inline; frontend and script checks are `node --test` files.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Run every tool through `nix develop --command ...` from the checkout you work in; cargo through
`scripts/with-nix-host-bridge.sh`. Format every touched Markdown, JSON and TypeScript file with prettier from the
worktree's own directory before committing. Commits are Conventional Commits, English, short, with no tool attribution
lines. A pull request merges with rebase-merge or a merge commit, never squash. Each pull request is its own topic branch
in its own worktree. No touched file may end over 500 lines.

**Stories** (spec.md): US1 a person sees what stays on their device (P1) · US2 a person deletes a clearable kind (P1) ·
US3 what must stay cannot be deleted and a new table cannot slip through (P1) · US4 delete everything that may be
deleted (P3) · US5 a person deletes an extension's device data at their own risk (P2, added 2026-12-15).

## Pull requests

| PR  | Tasks                | Delivers                                                                   |
| --- | -------------------- | -------------------------------------------------------------------------- |
| A   | T001-T004, T006-T012 | The registry, `LocalFolder`, the classification test, the protection (US3) |
| A2  | T005                 | The callers of the data folders move onto `LocalFolder`, one commit each   |
| B   | T013-T022            | Sizes, the list command and the page (US1)                                 |
| C   | T023-T038            | The deletion of one kind and the owners' hooks (US2)                       |
| D   | T039-T042            | Delete everything that may be deleted (US4)                                |
| E   | T043-T047            | The owners' answers, the e2e scenario, close-out                           |
| F   | T048-T055            | Extension data: the manifest declaration and "at own risk" (US5)           |

A is first and gates the rest: the registry is what B lists and C deletes. B and C each need A; C does not need B's page
but its e2e (T044) does. D needs C. Spec 111 consumes the registry (its plan adds its kind) and needs A only.

## Phase 1: Setup

- [x] T001 Create the module `src-tauri/src/local_data/mod.rs` with the types `Kind`, `Class`, `Scope`, `KindId` (a string
      newtype; `extension-data:<id>` is built from an extension id) and register `mod local_data;` in
      `src-tauri/src/lib.rs`; the types derive `ts-rs` so `src/types/bindings/LocalDataKind.ts` and its siblings are
      generated (plan, data-model.md).
- [x] T002 [P] Add the i18n keys for the page in `src/i18n/locales/en.json` and `src/i18n/locales/de.json`: the page title,
      the headings, built-in `settings.localData.kinds.<id>.name|purpose|loss|reason` and shared generic extension-data keys for
      runtime extension kinds (interpolating the extension name), the fixed sentence for
      shared kinds, the texts of the report (R9). A key script check (T022) keeps both files in step.

## Phase 2: Foundational (blocks every story)

- [x] T003 Write the failing test `src-tauri/src/local_data/folders_tests.rs`: every folder the app keeps resolves through
      `LocalFolder`, and the match that gives it a kind is exhaustive (a variant added without a kind does not compile;
      assert the list of variants equals the list in data-model.md).
- [x] T004 Implement `src-tauri/src/local_data/folders.rs`: `LocalFolder` (`VaultLogs`, `Models`, `Thumbnails`,
      `PastedAttachments`, `NotificationIcons`, `SharedFilesScratch`, `LogSnapshot`, `ExtensionFileScratch`,
      `SelfTestScratch`, `SelfTestReports`, `InstallationId`), `fn path(&self, app, vault) -> PathBuf` resolving through Tauri's path API and the existing
      `instances::vault_paths`, `fn kind(&self) -> KindId`, `fn scope(&self) -> Scope` (R2, R10, spec 111 R18).
- [x] T005 Move the callers of `app_cache_dir()` and the model and log folders onto `LocalFolder` without changing a path;
      add `scripts/check-local-data-folders.ts` to reject new direct Tauri data-directory resolvers outside
      `folders.rs` and the documented root-enumeration allowlist, and wire it into the existing check chain:
      `src-tauri/src/shared_files.rs`, `src-tauri/src/chat/pasted_attachments.rs`, `src-tauri/src/files/state.rs` (the
      constant `CACHE_FOLDER` of `files/thumbnails`), `src-tauri/src/notifications/system.rs`,
      `src-tauri/src/extensions/fs/mod.rs`, `src-tauri/src/diagnostic_log/commands.rs`, `src-tauri/src/models/paths.rs`. One
      commit per caller, each with the existing tests green; `git grep app_cache_dir src-tauri/src` then lists only
      `folders.rs` and the places that are not storage of ours (the platform probe, `files/picked.rs` and `files/local/places.rs`,
      which only list roots). Start with an inventory of every caller of `app_local_data_dir()` and `app_data_dir()`
      (`device/commands.rs`, `storage/wm_session_commands.rs`, `chat/peer/service.rs`, `contacts/commands/phone.rs`, `instances/paths.rs`):
      write down in `research.md` what each stores, give it a `LocalFolder` variant and a kind, and move it too; what is not
      understood lands under **other files** (protected).
- [x] T006 [P] Write the failing test `src-tauri/src/local_data/scan_tests.rs` for the folder walk: sizes of a fixture folder,
      a folder that does not exist (size 0, no error), a file that vanishes during the walk (skipped), a symlink (not
      followed).
- [x] T007 Implement `src-tauri/src/local_data/scan.rs`: `table_bytes(conn, tables)` from `dbstat` (table and indexes,
      `SUM(pgsize)`, as `extensions/registry/list.rs::data_bytes` does, matched by exact name not `LIKE`),
      `table_has_data` from row presence and `folder_has_data` from non-empty files (independent of allocated bytes),
      `folder_bytes(path)` by a walk, `free_in_file(conn)` from `PRAGMA freelist_count * page_size`, and the remainder
      kind **other files** (R8).

## Phase 3: User Story 3 - What must stay cannot be deleted, a new table cannot slip through (P1) - PR A

**Goal**: The registry exists, is complete for a migrated vault, and a protected kind cannot be deleted by any route.

**Independent Test**: The classification test passes on a migrated vault and fails, naming the table, when a migration
adds an unclassified one; every refusal test leaves the data unchanged.

- [x] T008 [US3] Write the failing test `src-tauri/src/local_data/registry_tests.rs`: open a fully migrated vault (run the
      migrations of `src-tauri/src/identity/` as `pre_rename_vault` does; the helpers of `src-tauri/tests/` are not reachable
      from a unit test), read `sqlite_master`, take every table that ends in `_no_sync`, and assert
      each is in `registry::TABLES` or is an extension-owned table (R2, R6); assert every registry table exists in that
      vault (no stale line); assert each kind has a class, a scope and, for protected, a reason key present in `en.json` and
      `de.json`. The failure message names the table and says "add it to `local_data/registry.rs`".
- [x] T009 [US3] Implement `src-tauri/src/local_data/registry.rs`: `TABLES: &[(&str, KindId)]` and `KINDS` with the
      classification of data-model.md (default protected, R3); `fn kind_of_table(name)` including the extension prefix rule
      (`extensions/ids.rs::TablePrefix`); `fn class_of(KindId) -> Option<Class>`.
- [x] T010 [P] [US3] Write the failing test `src-tauri/src/local_data/commands_tests.rs` (refusals): for every protected kind
      the clear command returns `Protected` and a hash of its tables and files is unchanged; an unknown id returns
      `NotFound`; with the vault locked every command fails (FR-011).
- [x] T011 [US3] Implement the guard in `src-tauri/src/local_data/clear.rs`: `fn authorize(kind) -> Result<Clearable>`
      that is the first line of every deletion and returns `Protected` for the class protected (R7); no function of the
      module takes a table name or a path.
- [x] T012 [US3] Add tests to `src-tauri/src/extensions/sql/` proving an extension's SQL against a protected table is
      refused by the authorizer. The catalog-action and page-command route tests belong with T036, where those routes are
      implemented.

**Checkpoint (PR A)**: `cargo test --lib local_data` passes; adding `x_no_sync` in a scratch migration makes T008 fail with
its name.

## Phase 4: User Story 1 - A person sees what stays on their device (P1) - PR B

**Goal**: A settings page lists every kind with size, purpose and class, and the sizes add up.

**Independent Test**: Open the page on a used vault: every kind is listed with a size and a class, a protected kind shows
its reason, the sizes add up to the total, a refresh shows current sizes.

- [x] T013 [US1] Write the failing test `src-tauri/src/local_data/list_tests.rs`: on a vault with rows in several kinds
      the list returns every kind with `bytes > 0` where data exists, the sum of `kinds.bytes` equals `totalBytes`
      (SC-005), one `extension-data` kind per extension that has rows, `canClear` only for clearable kinds with data, shared
      kinds carry `scope: shared`, a file in a managed folder that no variant names appears under **other files**.
- [x] T014 [US1] Implement `fn overview(app, db) -> LocalDataOverview` in `src-tauri/src/local_data/mod.rs` using
      `registry`, `scan` and `folders`; the folder walks run in `spawn_blocking`.
- [x] T015 [US1] Implement `local_data_list` in `src-tauri/src/local_data/commands.rs` and register it in
      `src-tauri/src/lib.rs` next to `diagnostic_log::commands::diagnostic_log_get`; require an unlocked vault.
- [x] T016 [P] [US1] Write the failing test `scripts/check-local-data.ts` (the repository's pure-module tests are `scripts/check-*.ts`, run with `node --test`; there is no `*.test.ts` beside `src/lib`): grouping of kinds (vault above shared, clearable
      and protected apart), formatting of sizes through `formatFileSize`, the total, that an empty kind offers no deletion.
- [x] T017 [US1] Implement `src/lib/localData.ts` (pure): grouping, totals, the key of the loss text of a kind, the
      confirmation text builder (R9; the shared sentence is added for `scope: shared`).
- [x] T018 [US1] Add the settings location to `src/lib/settings/registry.ts` (category `general`, with an overview row,
      title/description/keywords keys) and its component to `src/components/wm/appRoutes.ts`; extend the registry's existing
      test so the new location is covered.
- [x] T019 [US1] Build `src/components/settings/LocalDataView.vue` (the list, the total, the vault file's own size shown
      apart, a refresh button, the empty and locked states) and `src/components/settings/LocalDataKindRow.vue` (name,
      purpose, size, class badge, the reason of a protected kind, a delete button only when `canClear`), following the
      patterns of `DiagnosticLogSetting.vue` (`useErrorString`, toast on failure, ignore a stale reload).
- [x] T020 [P] [US1] Type the invoke through the generated bindings in `src/types/bindings/` and add the Tauri command name to
      the places the repository lists commands: `src-tauri/capabilities` only if it names commands one by one (check first; if it does
      not, this task is only the typed invoke).
- [x] T021 [P] [US1] Make the page findable in the settings search (`keywordsKey`: "storage", "delete", "log", "cache",
      "space") (SC-002); extend the search test.
- [x] T022 [P] [US1] Add `scripts/check-local-data-texts.ts` (run by the existing check script chain, as
      `check-agent-actions.ts`): every kind id of `registry::KINDS` (exported as JSON by a test or listed in
      `src/lib/localData.ts`) has name, purpose and loss or reason in both locale files.

**Checkpoint (PR B)**: the page shows the kinds on a real vault; `pnpm check:local-data` passes. The delete button of a row
is not in PR B (T019 lists it): there is no command to call yet, so a button would do nothing; it comes with T037.

## Phase 5: User Story 2 - A person deletes a clearable kind (P1) - PR C

**Goal**: A confirmed deletion removes a clearable kind permanently, leaves nothing readable, never leaves it half deleted,
and reports what it freed.

**Independent Test**: Delete the diagnostic log and the core `self-test` kind: the confirmation names the
loss, the kinds are empty afterwards, the freed space is reported, the app works, the other kinds are unchanged.

- [x] T023 [US2] Write the failing test `src-tauri/src/local_data/clear_tests.rs` (tables): the rows of a kind are deleted in
      one transaction; a forced failure on the second table leaves the first table's rows in place; other kinds are
      unchanged; the vault file is smaller after `VACUUM`; `PRAGMA secure_delete` reads 1 on the connection (R4); the total of
      `local_data_list` falls by the size of the kind (SC-005); and a marker string written into a table of the kind is
      found by no byte search of the vault file and its `-wal` after the deletion, read through the key (a plaintext export
      of the file, or an unencrypted fixture of the same code path) while the same search finds it before (FR-004, SC-003);
      a busy WAL checkpoint after the retry limit reports `compacted: false` and does not claim old pages were removed.
- [x] T024 [US2] Implement the table path in `src-tauri/src/local_data/clear.rs`: `BEGIN IMMEDIATE`, `DELETE FROM` each table of
      the kind, `COMMIT`, then `VACUUM` and `PRAGMA wal_checkpoint(TRUNCATE)` on the raw connection
      (`Database::with_connection`, as `storage/maintenance.rs`); read and retry the checkpoint busy result, and report
      compaction as incomplete if it remains busy (old pages may remain in `-wal`). Include the report with `freedBytes`.
- [x] T025 [P] [US2] Write the failing test for the free-space rule in `src-tauri/src/local_data/clear_tests.rs`: with too
      little free space (an injected `free_space`, as `files/transfer/local.rs` takes one) the rows are deleted, `compacted`
      is false and `needsBytes` is set; the file opens afterwards.
- [x] T026 [US2] Implement the free-space step using the `free_space` helper of `files/transfer/sync_copy.rs` (move it to a
      shared place if it is private there).
- [x] T027 [US2] Write the failing test for folders and interruption in `src-tauri/src/local_data/clear_tests.rs`: a folder
      kind is renamed to `<name>.deleting`, then removed; a failure of the table step renames it back; a leftover
      `.deleting` folder is finished or restored by `local_data::recover(app, db)` according to whether the kind still has
      rows (SC-006); a file that cannot be removed leaves `left` filled and the kind not reported as deleted (US2 scenario 6); on Windows a
      folder with an open file cannot be renamed, so the test holds a file open and expects `left` with that reason and the
      kind whole; a concurrent kind writer is blocked from before the rename until recovery finishes, and recovery never
      restores the folder when it finds rows after a committed deletion.
- [x] T028 [US2] Implement the folder path and `recover` in `src-tauri/src/local_data/clear.rs`; call `recover` once in the
      session start next to `storage::maintenance` (find the call in `instances/open.rs`), before enabling kind writers;
      never fail the open (log only), but block writers and report incomplete recovery if rows exist after a committed delete.
- [x] T029 [US2] Write the failing test for `busy` in `src-tauri/src/local_data/clear_tests.rs`: a kind whose owner says
      busy returns `Busy{kind}` and changes nothing; the command does not wait.
- [x] T030 [US2] Implement the owners' hook in `src-tauri/src/local_data/mod.rs`: `trait Owner { fn busy(&self) -> Option<String>; fn
before(&self) -> Result<()>; fn after(&self) }` registered per kind in `registry.rs`; acquire a per-kind write barrier before
      folder rename and hold it through deletion, compaction, checkpoint and recovery; every kind writer uses that barrier.
      Kinds without an owner use the default (not busy, nothing before or after).
      Done in `owner.rs` (the registry stays data-only) and `barrier.rs`. Only the barrier infrastructure exists: no kind has
      both tables and folders yet, so no writer checks it; the first such kind (spec 111's self-test) must.
- [x] T031 [P] [US2] Diagnostic log owner: `src-tauri/src/diagnostic_log/` gets `clear()` that flushes the sink, truncates the
      current file through the sink's own writer and removes the archives (`haex.log.1` …); test in
      `src-tauri/src/diagnostic_log/clear_tests.rs`: after the call the sink writes the next line to a fresh file and no
      old line is in any file.
- [x] T032 [P] [US2] Extension data owner: `kind_of_table` and `scan` already group by prefix (T009, T007); include kept
      data of removed extensions until `purge_kept_data` runs. Protect `_no_sync` tables by default; only clear them when
      the last verified signed manifest explicitly opts in. `clear` removes rows of one extension only and keeps its synced
      tables; a test proves a second extension and the core tables are unchanged (R6).
      Not done in PR C2b: no manifest field lets an extension declare its device data clearable yet, so every
      extension's data stays protected, which is the default this task asks for. The opt-in needs a manifest field
      and a signature check of its own.
      Superseded on 2026-12-15 (operator, spec clarification of that day): the manifest declares which tables are safe,
      the rest becomes "at own risk" instead of protected. The work moves to Phase 8 (T048-T055); tick this task with
      T052.
      Done in PR F with T052.
- [x] T033 [P] [US2] Development extensions owner: `before` unloads the development versions through the extension host
      (`src-tauri/src/extensions/dev.rs`), then the three tables are cleared; test in `src-tauri/src/extensions/dev_tests.rs`
      or `local_data/clear_tests.rs` that none is loaded afterwards.
- [x] T034 [P] [US2] Models owner (shared): `busy` is true while a download or an import runs (`src-tauri/src/models/cancel.rs`,
      `download.rs`) or a model is active in a chat session (keep the refusal until that session releases it); an exclusive
      registry guard blocks new downloads/imports from starting during removal; the folder `models/` is removed; the model
      rows that point at removed files are handled the way the
      existing "delete a model" path handles a missing file (check `models/commands.rs`; test that the list of models shows
      them as not installed and does not error). The list is built from a scan of the folder, so a removed file is simply not
      listed; `scan_installed_slug_dirs_on_a_missing_root_is_empty_not_an_error` in `models/commands_tests.rs` covers the empty case.
- [x] T035 [US2] Implement `local_data_clear` in `src-tauri/src/local_data/commands.rs` (authorize, owner busy, owner before,
      tables, folders, owner after, event `local-data://changed`), register it in `src-tauri/src/lib.rs`; the report carries
      `scope`; a test asserts the sizes of `local_data_list` before and after (SC-005).
- [x] T036 [US2] Add the catalog actions `settings.localData.clear` and `settings.localData.clearAll` with scope `guardrails`
      to `src/lib/actions/settingsActions.ts` and their handlers to `src/stores/settingsActionHandlers.ts`; add T012's route
      tests proving the actions are not in `set_agent_actions` and page commands refuse a protected id; `check:agent-actions`
      stays green.
      Only `settings.localData.clear` is added here; `clearAll` comes with PR D (T039+). The tests are in
      `scripts/check-local-data.ts`, which the page checks already use, not in `src/lib/localData.test.ts`.
- [x] T037 [US2] The confirmation and the result in `src/components/settings/LocalDataView.vue`: the confirmation shows the loss
      text (and the fixed sentence for a shared kind, FR-013) and nothing is invoked before the person confirms; the result
      shows the freed space, and when `compacted` is false or `left` is not empty, why (FR-012). A test in
      `src/lib/localData.test.ts` covers the texts for a shared kind, a busy kind and a partial result.
- [x] T038 [US2] Refresh the page on `local-data://changed` and after a deletion; guard against overlapping deletions (a second
      click while one runs does nothing).

**Checkpoint (PR C)**: `cargo test --lib local_data` and the page flow of quickstart steps 3 and 4 work.

## Phase 6: User Story 4 - Delete everything that may be deleted (P3) - PR D

**Goal**: One action deletes every clearable kind after one confirmation and leaves protected kinds byte for byte alone.

**Independent Test**: With data in several kinds, delete all: every clearable kind is empty, every protected kind's hash is
unchanged, a busy kind is reported as left.

- [x] T039 [US4] Write the failing test in `src-tauri/src/local_data/commands_tests.rs`: `local_data_clear_all(false)` clears every
      clearable vault kind with data, leaves shared kinds, leaves protected kinds with an unchanged hash (SC-007); with
      `true` it also clears shared kinds; a busy kind is left with its reason and the others are cleared (US4 scenario 2).
- [x] T040 [US4] Implement `local_data_clear_all(includeShared)` in `src-tauri/src/local_data/commands.rs` by calling the single
      deletion per kind in the registry's order; one report per kind.
- [x] T041 [US4] The "Delete everything that may be deleted" button in `src/components/settings/LocalDataView.vue`: one
      confirmation that lists each loss, a separate switch for shared kinds that names the other vaults, the per-kind result
      list after it.
- [x] T042 [P] [US4] Tests in `scripts/check-local-data.ts` for the combined confirmation text (every loss listed once, the
      shared sentence only with the switch).

## Phase 7: Polish and close-out - PR E

- [x] T043 Settle the five "owner" lines of data-model.md: for chat files, chat gate, sync rules, contacts link and agent
      browser (and storage tests), read the owner's spec, write what a person loses, and either keep the kind protected with
      the real reason or move it to clearable with its loss text and the owner hook; each change is a one-line registry
      change plus its text keys. Record the answers in `research.md` ("Open points").
      Done in PR E for the reasons: four kinds stay protected with their real reason; `agent-browser` and `storage-tests`
      are judged safe and move to clearable in a follow-up.
- [x] T044 [P] End-to-end scenario `scripts/e2e/scenarios/local-data-clear.test.ts`: open the page, delete the diagnostic log,
      check the size, lock and unlock, check that the log writes again; try the delete button of a protected kind (there is
      none); run it in CI through `workflow_dispatch` `e2e_scenario`.
- [x] T045 [P] The vault copy case (spec edge case): a test in `src-tauri/src/local_data/copy_tests.rs` (the fixture is crate-internal) that copies a vault file, opens it as another
      device, and shows its device-local data as data of this device that can be deleted, while the first copy is unchanged
      (ADR 0001).
- [x] T046 [P] Add a short section "Device-local data" to the developer documentation that says how to add a table or folder
      (the test names the line to edit) and links ADR 0001; add a row to `plans/README.md`.
- [ ] T047 Run `quickstart.md` on a desktop vault and on the Pixel; record sizes and the freed space in `spec.md` ("Results")
      and tick SC-002 by a person finding the page unaided (a named check, not a claim); measure the list on a vault of about 1 GB (under 1 s) and a
      deletion of about 100 MB (under 10 s) and record both (plan, Performance Goals).

## Phase 8: User Story 5 - Extension data at own risk (P2) - PR F

**Goal**: An extension's device-local data splits into what its signed manifest declares safe (clearable) and the rest
(at own risk); the person can delete the rest one extension at a time after a warning they acknowledge, never by "delete
everything" and never through an agent (FR-014, FR-015, SC-009, research R6).

**Independent Test**: A test extension with one declared and one undeclared `_no_sync` table: two kinds; the declared one
deletes with the normal confirmation; the other only with the ticked warning; delete-all and an unacknowledged call leave
it byte for byte; the extension's synced tables, the other extensions and the core kinds are unchanged.

- [x] T048 [US5] Write the failing tests in `src-tauri/src/local_data/extension_kinds_tests.rs`: an extension whose manifest
      declares `localData.clearable: ["a_no_sync"]` and that owns `a_no_sync` and `b_no_sync` gives
      `extension-cache:<id>` (class clearable, `a`) and `extension-data:<id>` (class `atOwnRisk`, `b`); no declaration, a
      field of the wrong type, or a removed extension whose data was kept puts every table in `extension-data:<id>`; a
      declared synced table or a declared table that does not exist is ignored; the classification test of R2 still finds
      every table in exactly one kind.
- [x] T049 [US5] Read `localData.clearable` (an array of strings; any other type counts as absent) into `Manifest` in
      `src-tauri/src/extensions/bundle/manifest.rs`, and keep it with the installed extension so the registry reads the
      declaration of the last verified manifest (find where install stores the other manifest fields; a migration only if a
      column is needed). Test in the manifest's existing `*_tests.rs` file.
- [x] T050 [US5] Split the extension kinds in `src-tauri/src/local_data/mod.rs` and `scan.rs` (today `EXTENSION_DATA`):
      add `extension-cache:` and the class `AtOwnRisk` to `LocalDataClass` (bindings regenerate), sizes per kind by the
      declaration; `canClear` true for clearable and `atOwnRisk` kinds with data. T048 passes.
- [x] T051 [US5] Write the failing tests in `src-tauri/src/local_data/extension_clear_tests.rs`: `local_data_clear` of an
      `atOwnRisk` kind without `acknowledgeRisk` refuses with `NeedsAcknowledgement` and changes nothing; with it, only that
      extension's undeclared `_no_sync` tables are empty, while its synced tables, its `extension-cache` kind, a second
      extension and the core kinds keep their hashes; `local_data_clear_all` with the `atOwnRisk` id named leaves it byte
      for byte (SC-009); the catalog action called by an agent is refused (R7).
- [x] T052 [US5] Implement it: `acknowledge_risk` on `local_data_clear` in `src-tauri/src/local_data/commands.rs` and the
      error `NeedsAcknowledgement{kind}`; `clear_all` skips `atOwnRisk` kinds; the catalog action
      `settings.localData.clear` takes `acknowledgeRisk`; the owner hook (`owner.rs`) stops the extension's windows and
      backend before either extension kind is deleted, as disabling it does (`src-tauri/src/extensions/registry/remove.rs`
      `set_enabled`), and it starts again afterwards. T051 passes; tick T032.
- [x] T053 [US5] The page, `src/components/settings/LocalDataView.vue` and a new warning dialog component: "at own risk"
      kinds are marked as such and apart from the clearable ones; the dialog is destructive, names the extension and says
      each point of FR-015; the delete button stays disabled until the person ticks "I understand that this data may be
      lost for good"; the call passes `acknowledgeRisk: true`; the delete-all confirmation never lists an `atOwnRisk` kind.
      Texts in de and en: `localData.kind.extension-cache.*`, `localData.kind.extension-data.warning`, the tick box.
      Errors only as toasts, no success line.
- [x] T054 [P] [US5] Checks in `scripts/check-local-data.ts`: the warning text names the extension and holds all four
      statements of FR-015 in both languages; the button is disabled until the tick; the delete-all list leaves out
      `atOwnRisk` kinds.
- [x] T055 [P] [US5] vault-sdk (haex-space/vault-sdk): add `localData.clearable` to the manifest type and its documentation,
      saying that the listed tables must be ones the extension rebuilds and that the rest is deletable only at the
      person's own risk. No bundle format change: `haex-bundle` signs optional fields as they are. Then the e2e scenario
      `scripts/e2e/scenarios/local-data-extension.test.ts` with a test extension that declares one of two tables, built
      like the existing e2e extension fixtures: the cache kind deletes with the normal confirmation; the other kind's
      button is disabled until the tick, its deletion leaves the synced data, and the extension starts again.
      Done in PR F: vault-sdk PR #147 adds the type; the test extension is
      `src-tauri/tests/fixtures/extension_e2e/local-data/` (built by `tests/extension_e2e_fixtures.rs`). The e2e
      checks the synced data only through the Rust test of T051 (the fixture keeps no synced table); the extension's
      tabs close in the page before the deletion (`LocalDataView.vue`), its backend calls drain in the command.

## Dependencies and order

```text
T001 → T003-T007 → T008-T012 (PR A) → T013-T022 (PR B)
                              └──────→ T023-T038 (PR C) → T039-T042 (PR D)
T043 needs the owners' specs, any time after A; T044 needs B and C; T045-T047 need C.
T048 → T049 → T050 → T051 → T052 → T053 (PR F, needs C and D); T054 with T053; T055 after T052.
```

Parallel inside a phase: T006 with T003-T005; T010 with T008; T016 with T013; T020-T022 together after T015; T025, T031-T034
together after T024/T030; T042 with T041.

## Implementation strategy

PR A is the smallest useful step: it makes the guarantee (FR-007) true for all later work, and spec 111 can use it at once.
PR B alone is already useful (the spec's US1 stands alone). PR C is the point of the feature. D and E are short.
