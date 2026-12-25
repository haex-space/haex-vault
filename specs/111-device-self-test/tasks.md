# Tasks: Device self-test

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Where**: this repository (haex-vault). Paths are relative to the repository root. The mailbox server is another
repository (T049 only fixes what this repository sends).

**Tests**: required (the constitution asks for tests with a behavior change). Written first and seen to fail. Rust tests
live in `*_tests.rs` files next to the module, never inline; frontend and script checks are `node --test` files.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Run every tool through `nix develop --command ...` from the checkout you work in; cargo through
`scripts/with-nix-host-bridge.sh`. Format every touched Markdown, JSON and TypeScript file with prettier from the
worktree's own directory before committing. Commits are Conventional Commits, English, short, with no tool attribution
lines. A pull request merges with rebase-merge or a merge commit, never squash. Each pull request is its own topic branch
in its own worktree. No touched file may end over 500 lines.

**Stories** (spec.md): US1 a person runs the self-test and gets a report (P1) · US2 the self-test runs only in a test vault
(P1) · US3 checks run inside a real extension frame (P2) · US6 a person tests their own vault configuration (P2) · US7 a
person sends a report (P2) · US4 reports of several devices side by side (P3) · US5 measurements judged only on reference
devices (P3).

**State of the neighbours (2026-12-10)**: spec 112 is on `main` (registry with the kind `self-test`, `LocalFolder::
SelfTestScratch` and `SelfTestReports`, `barrier::writers_allowed`, `clear_tables::compact`, `local_data_clear`). Migrations
`0074` and `0075` were taken; T003 took `0076`. ADR `0030` is taken, so the ADR of T001 is
`0031`. The scrub rule is built by spec 117 (`src-tauri/src/report/scrub.rs`, its T034/T035); G needs it.

## Pull requests

| PR  | Tasks     | Delivers                                                                                          |
| --- | --------- | ------------------------------------------------------------------------------------------------- |
| A   | T001-T011 | ADR, the three tables, the gate, the declaration commands, the answers to the open points         |
| B   | T012-T019 | The published test vault: identity, fingerprint, refusals of sync, link, share, builder, CI (US2) |
| C   | T020-T033 | The run engine, the app's suites, the report, the log, cleanup, the commands (US1 backend, US5)   |
| D   | T034-T040 | The developer page: run, results, save, delete, declare (US1 page, US6 page)                      |
| E   | T041-T044 | Proof that nothing syncs and nothing of the vault is in a report (US6)                            |
| F   | T045-T053 | The test extension and the host call (US3)                                                        |
| G   | T054-T060 | Scrub, public ticket, private channel (US7)                                                       |
| H   | T061-T062 | The merge script (US4)                                                                            |
| I   | T063-T067 | End-to-end, the real devices, close-out                                                           |

A gates everything. B needs A. C needs A (the gate) and runs in a declared vault, so it does not wait for B. D needs C. E needs
C and the declaration of A. F needs C. G needs C and spec 117's scrub. H needs only the report schema (it can start after
A). I is last.

## Phase 1: Setup

- [x] T001 Write `docs/adr/0031-test-vault-passphrase-per-build.md`: each build generates a passphrase for
      the published test vault, delivers it only with the matching artifact, and never commits it or the encrypted vault
      (research R3, constitution I). This is the condition of the constitution check.
- [x] T002 [P] Create the module `src-tauri/src/selftest/mod.rs` (state type `SelfTest` with the one-run guard, the event
      names `selftest://progress`, `selftest://state`, `selftest://window-checks`) and register `mod selftest;` in
      `src-tauri/src/lib.rs`; types that reach the page derive `ts-rs` into `src/types/bindings/`.
- [x] T003 Write the migration `src-tauri/src/identity/migrations_selftest.rs` with the tables
      `selftest_state_no_sync` (one row, `CHECK (id = 1)`), `selftest_runs_no_sync` and `selftest_results_no_sync`
      (`ON DELETE CASCADE`, primary key `(run_id, seq)`) exactly as in [data-model.md](data-model.md), hand-written like
      0074 and 0075 (`drizzle:generate` is broken), registered in `haex_migration_source`. In
      `src-tauri/src/local_data/registry.rs` put the runs and results tables under the kind `self-test` and the state
      table under a new kind `self-test-state`, class `Protected`, with its reason text in `src/i18n/locales/{en,de}.json` like the other protected kinds, so the
      classification check passes and "delete all results" cannot end a declaration. Test first in
      `src-tauri/src/identity/migrations_selftest_tests.rs`: the tables exist after the migration, a second state row is
      refused, deleting a run deletes its results, the registry names every table, and `local_data_clear("self-test")`
      leaves the state row (declaration, reference mark) as it was.

## Phase 2: Foundational (blocks every story)

**Open points of research.md, answered before the code that depends on them.** Each answer is a short section appended to
research.md ("Answers, 2026-12-..") with file and function names, so the code tasks can cite them.

- [x] T004 [P] Inventory the entry points that start sync, link a device or share, to refuse them in the published vault
      (R2): the sync endpoint start in `instances/session_services.rs`, `instances/link_vault.rs`,
      `sync/connection_commands.rs`, the share commands of files and contacts, and any other `grep` finds. List them in
      research.md.
- [x] T005 [P] Find the tables the replica reads for outbound changes (R10): `haex_crdt_dirty_tables`, the change log and the
      progress vectors, read in `sync/replica.rs`. Record exactly which rows and columns make up "what the sync would send".
- [x] T006 [P] Read `src-tauri/src/extensions/agent_tools/` (`tool.rs`, `frame_request.rs`, `registration.rs`) and decide how
      the app calls `selftest_run` without the agent's per-call prompt (R7): call the registry's link directly, or add a
      host caller with the same limits. Record the decision and the limits.
- [x] T007 [P] Decide where the embedded bundle of the test extension lives in the app's resources and what it adds to the
      installers (R7), and record it.
- [x] T008 Write `src-tauri/src/selftest/suite.rs` first as types and tests (`suite_tests.rs`): `Check` (id, suite,
      dependencies, deadline, `run`), `Outcome` (`Passed`, `Failed{tried, seen}`, `Skipped{reason}`,
      `NotApplicable{reason}`, `Measurement{value, unit, target}`), `Suite`, and the registry of suites; ids are unique.
- [x] T009 Write `src-tauri/src/selftest/store.rs` with tests first (`store_tests.rs`): insert a run, insert a result as it
      arrives, read a run and its results, list runs with the space each takes, delete a run (cascade), every write asks
      `barrier::writers_allowed("self-test")` and is refused while the kind is being cleared. Add `SelfTestOwner` in
      `src-tauri/src/selftest/owner.rs`, registered in `owner_of("self-test")` of `local_data/owner.rs`: `busy` while a run
      is active (the deletion is refused with the reason), nothing else (the scratch folders are the kind `cache`, not this one); test first in
      `owner_tests.rs`.
- [x] T010 Write `src-tauri/src/selftest/eligibility.rs` with tests first (`eligibility_tests.rs`): developer mode off gives a
      refusal; an ordinary vault gives `Refused(reason)`; a declared vault gives `Declared`; the answer is computed from the
      one declaration row and nothing else is read; a refused start leaves the vault file byte for byte the same (SC-003,
      hash the file around the attempt).
- [x] T011 Write `src-tauri/src/selftest/declaration.rs` and the commands `selftest_status`, `selftest_declare`,
      `selftest_undeclare`, `selftest_set_reference` in `src-tauri/src/selftest/commands.rs` (register in
      `command_list.rs`; no catalog action, they are guardrails): tests first for declare (refused for the published vault),
      undeclare (refused for the published vault, FR-009), the reference mark, and that all of it is stored only in
      `selftest_state_no_sync`. A copy of the vault file keeps the declaration and the results (FR-007; the pattern of
      `local_data/copy_tests.rs`).

**Checkpoint**: the gate answers, the state is stored, nothing runs yet.

## Phase 3: User Story 2 - the self-test runs only in a test vault (P1)

**Goal**: the published vault is recognised by identity and content fingerprint, never syncs, links or shares, and anyone
can build and open it.

**Independent Test**: open an ordinary vault with developer mode on and try to start: refused, the file unchanged. Open the
published vault: the known entries, a banner, sync, link and share refused, no connection opened.

- [x] T012 [P] [US2] Write `src-tauri/src/selftest/published_tests.rs` first: the content fingerprint is the SHA-256 over a
      canonical dump (table names sorted, rows sorted by primary key, values length-prefixed) of every synced table except
      the per-device ones (R2); it is the same for two builds from the same seed, changes when one synced row is edited, and
      does not change when a `_no_sync` table is written (a run does not change it).
- [x] T013 [US2] Implement `src-tauri/src/selftest/published.rs` until T012 passes: identity check against the constant, the
      fingerprint, the verdict `Published` only when both hold; wire it into `eligibility.rs` (a vault that carries the
      identity but a different fingerprint is refused as any vault, unless declared).
- [x] T014 [P] [US2] Write the test that fails when a start-sync, link or share entry point ignores the flag
      `AppState::published_test_vault` (`src-tauri/src/selftest/published_refusals_tests.rs`, one case per entry point of
      T004; no connection is opened, SC-004).
- [x] T015 [US2] Set `AppState::published_test_vault` at the unlock after the check and make every entry point of T004 read
      it and refuse with a reason, until T014 passes.
- [x] T016 [P] [US2] Add `src-tauri/examples/build_test_vault.rs`: builds deterministic content from a public seed (identity,
      device names, known entries, and the test extension installed from its bundle when F has landed), generates a fresh
      passphrase for the build, and prints the content fingerprint. A test (`build_test_vault_tests.rs` beside the module it
      uses) builds twice and compares fingerprints. The encrypted file and passphrase are never committed; the output path
      is in `.gitignore`.
- [x] T017 [US2] Put the fingerprint and the identity constant in the app (`published.rs`) and add a CI job that builds the
      vault, checks that its fingerprint equals the constant, and uploads the vault and generated passphrase together as one
      workflow artifact. Do not write the passphrase to logs or tracked files.
- [x] T018 [P] [US2] The banner that names a test vault (published or declared) on every window of the vault:
      `src/components/settings/developer/TestVaultBanner.vue` in the workspace shell, texts in `src/i18n/locales/{en,de}.json`
      with a `data-testid`; a check in `scripts/check-templates.ts` style that the banner is mounted.
- [x] T019 [US2] Test that opens the built vault on Linux in CI (`scripts/e2e/scenarios/selftest-published-vault.test.ts`):
      opens with the passphrase paired with the artifact, holds exactly the documented entries, shows the banner, sync, link and share are
      refused or absent (SC-004). It takes the vault from the artifact of T017. macOS, Windows and Android are checked in T064.
- [ ] T067 [US2] Attach the `published-test-vault` artifact to a release and update the quickstart to use that release asset (R3).

**B note (2026-12-16)**: the content fingerprint skips the tables of `published::PER_DEVICE` (device list, content keys,
known devices, own card, preset marketplace, preferences): two builds of the same seed differ in exactly those, and a device
that opens the vault adds its own rows there (measured, `vault_builder_tests`). The refusals sit in `link_code_create`,
`link_confirm`, `device_remove`, `admission_decide`, `sync_servers_set` and `file_share_save`; the sync service and the file
rules do not start (`AppState::published_test_vault`, set at the unlock). `link_join_*` creates a new vault with none open,
so the flag does not apply. CI builds the vault in the `no-default` Rust leg and uploads it as the artifact
`published-test-vault`. T019 imports that exact artifact in the e2e shard. The release workflow now downloads and attaches
the artifact; T067 remains open until a release publishes it and the quickstart can point to that release asset.
The chat with contacts is restricted the same way (review of PR #1420, operator decision): the per-build device keys are
public, so `chat::peer::service::start_for_active_instance` does not start (no Nostr connection), and
`chat::peer::commands::messages::session` (the lookup behind every send, read and download of the chat),
`chat_request_answer` and `chat_blossom_check` refuse with the published-vault reason. Cases in
`published_refusals_tests.rs`; `chat_peer_send`, `chat_request_answer` and `chat_blossom_check` are asserted in T019.

## Phase 4: User Story 1 - a person runs the self-test and gets a report (P1) · includes US5

**Goal**: start from the page, every check ends in one of four outcomes or is a measurement, the report names the device
and holds the log lines, and the person can save and delete it.

**Independent Test**: in a declared vault with developer mode on, start the platform suite: every check ends, the report
names the device, the saved file holds the page's results; a forced failure skips its dependants with the reason.

- [x] T020 [P] [US1] Write `src-tauri/src/selftest/runner_tests.rs` first: checks run in order; a failed check skips its
      dependants with the failed check as the reason and the others still run (US1 scenario 2); a deadline turns a stalled
      check into `Failed` that says where it stopped; developer mode switched off between checks ends the run as `stopped`
      with a note; a second start is refused while one runs (FR-019); each result is stored and emitted as it arrives.
- [x] T021 [US1] Implement `src-tauri/src/selftest/runner.rs` until T020 passes (`tokio::time::timeout` per check, the guard
      of T002, the gate of T010 first, `selftest://progress` and `selftest://state` events).
- [x] T022 [P] [US5] Write the measurement tests in `src-tauri/src/selftest/measurement_tests.rs`: the same slow value is `Failed` on a reference device and `Measurement` with `judged: false`
      on any other (SC-008); the report shows value and target.
- [x] T023 [US5] Implement the judging in `runner.rs` from the reference mark of `selftest_state_no_sync` (R15), until T022
      passes.
- [x] T024 [P] [US1] Move the steps of `platform_probe.rs` into `src-tauri/src/selftest/suites/platform.rs`
      (`encrypted_vectors` in suite `vectors`, `all_files` on Android, `speech_detection` under feature `voice`); the probe
      calls them and keeps `HAEX_PROBE` working. Tests: `platform_probe_tests.rs` keeps passing, each step maps to
      `Passed` or `Failed`, a function the system lacks is `NotApplicable` with the reason (US1 scenario 4).
- [x] T025 [P] [US1] Write the `files` suite (`suites/files.rs`: open, read at offsets, a link swap, the refusal on a system
      without free paths; too little free space skips the big-file checks with the reason and the free space) with
      `suites/files_tests.rs` first.
- [x] T026 [P] [US1] Write the `media` suite (`suites/media.rs`: the media server's range requests and tokens) with
      `suites/media_tests.rs` first.
- [x] T027 [P] [US1] Write the `memory` suite (`suites/memory.rs`: the app's resident memory around a big read, a measurement
      with the target of spec 109) with `suites/memory_tests.rs` first.
- [x] T028 [US1] Write `window_checks.rs` with tests first (`window_checks_tests.rs`): asks the window to run its checks by
      `selftest://window-checks`, takes the steps back through `selftest_window_steps`, a window that does not answer in
      time is a failed check that says where it stopped; move the web-view steps of `src/lib/platformProbe*.ts` behind it.
- [x] T029 [P] [US1] Write `report_tests.rs` first for `report.rs`: the report is built from typed structs, holds per check
      name, suite, outcome, duration and detail, for a failure what was tried and seen, per run the times, the summary,
      `vaultKind` and the environment of the schema (`os`, `webView`, `appVersion`, `deviceModel`, `memoryBytes`,
      `freeBytes`, `referenceDevice`), the text rendering lists the environment, then the failed checks, then the rest, and
      the JSON matches [contracts/report-schema.md](contracts/report-schema.md) version 1.
- [x] T030 [US1] Implement `report.rs` until T029 passes, with the log lines of the run read through
      `diagnostic_log::rotation::files_oldest_first` between the run's start and end (R9); every step logs through `log`
      with target `selftest` and the run id in the line; the run raises the level to verbose and restores it at the end
      (stored in `level_before`); a test checks every report holds the environment and log lines (SC-007).
- [x] T031 [P] [US1] Write `cleanup_tests.rs` first for `cleanup.rs`: at the next start every scratch folder under
      `LocalFolder::SelfTestScratch` is removed, runs left in `running` become `interrupted`, the stored log level is
      restored, buffer rows of an interrupted run of an extension are removed (R19, FR-018); the published vault's
      fingerprint is checked at the start and the end of a run and a difference is a failed check. A run changes no synced row, so the published vault needs no reset: the unchanged fingerprint is
      the proof of "restored to its known state" (FR-018, US2 scenario 4).
- [x] T032 [US1] Implement `cleanup.rs` until T031 passes and call it at the start of the app's vault session.
      Not in this step: the published vault's fingerprint check (stage B, `published.rs`) and the buffer rows of an
      extension's interrupted run (stage H, no such rows exist yet).
- [x] T033 [US1] Add the commands `selftest_suites`, `selftest_start`, `selftest_stop`, `selftest_window_steps`,
      `selftest_runs`, `selftest_run`, `selftest_report_save` (writes `<vault>/selftest/<run_id>.json`, `.txt` and the
      scrubbed copy when G exists), `selftest_delete_run` (`DELETE` by run id, then `clear_tables::compact`, returns the
      `LocalDataReport`) to `commands.rs` and `command_list.rs` per [contracts/commands.md](contracts/commands.md); tests
      first in `commands_tests.rs`: a refused start writes no row, a deleted run is gone from the file (SC-014), deleting
      results does not touch the diagnostic log (FR-024), and no catalog action exists for any of these commands (nothing
      outside the app starts a run, FR-010; `pnpm run check:agent-actions`).

**Checkpoint**: a run of the app's own suites works from commands alone.

## Phase 5: The developer page (US1, US6)

- [x] T034 [P] [US1] Add the category `developer` to `SettingsCategoryId` in `src/lib/settings/registry.ts`, shown only while
      developer mode is on (the sidebar reads the same setting as `useExtensionHost`), with the overview entry "Self-test";
      the pure logic (grouping, summary, the confirmation texts) in `src/lib/selftest.ts` with `scripts/check-selftest.ts`
      (`pnpm run check:selftest`) written first.
- [x] T035 [US1] `src/components/settings/developer/SelfTestView.vue` and `RunView.vue`: the suites and their checks, start
      and stop, the results as `selftest://progress` delivers them, the environment, text only (no `v-html`), every control
      with a `data-testid`; texts in `src/i18n/locales/{en,de}.json`.
- [x] T036 [P] [US1] `ReportView.vue`: the saved runs with the space each takes, save the report (the page tells where the
      file is), delete one run after a confirmation; "delete all" calls `local_data_clear("self-test")` (spec 112).
- [x] T037 [P] [US6] The declaration on the page: declare after the confirmation that says what the self-test does (reads
      configuration and state, writes only its own results to storage that does not sync), end the declaration after a
      confirmation, the reference-device switch with its confirmation; the published vault offers neither.
- [x] T038 [US1] The page's guidance for a first run (SC-006): the steps are shown on the page (open the test vault, switch
      developer mode on, run, save), and the texts say which way of sending fits which report (FR-023).
- [x] T039 [P] [US1] Add `check:selftest` to the CI frontend checks and run `pnpm run check:templates` and
      `tsc --project tsconfig.scripts.json`.
- [x] T040 [US1] e2e `scripts/e2e/scenarios/selftest-run.test.ts`: declare a vault, run the platform suite, every check ends
      in an outcome, the saved file holds the page's results, delete the run and see it gone; run in CI with
      `workflow_dispatch` `e2e_scenario=selftest-run`.
      D note: the page reads `published` from `selftest_status` (a new field; `published::is_published` is a stub
      until stage B, so the published vault's "offers none" shows only then). `ReportView` deletes one run with
      `selftest_delete_run` and all with `local_data_clear("self-test")`. Not run locally: the e2e scenario and
      `nuxt typecheck`; CI runs them.

## Phase 6: User Story 6 - proof that a run writes nothing that syncs (P2)

- [x] T041 [P] [US6] Write `src-tauri/src/selftest/sync_digest_tests.rs` first for the digest of T005: equal before and after
      a run in a vault that syncs (SC-009); a deliberate write to a synced table by a test check changes it, including when
      a parked group holds the transport cap, so the test proves the digest covers changes that will be sent later.
- [x] T042 [US6] Implement `sync_digest.rs` until T041 passes and make the runner take the digest before and after and fail
      the run when the second holds a cell the first lacks. The digest is the one of research A2: every synced cell this device
      wrote as the scan reads it, before the served cap drops any, read in one hold of the connection.
- [x] T043 [P] [US6] Test in `src-tauri/src/selftest/report_content_tests.rs`: a vault seeded with known secrets runs the
      whole engine; none of them is in the report or in its log lines (SC-011); the same run makes no outgoing network call (FR-020: a fake
      endpoint counts zero requests).
- [x] T044 [US6] e2e `scripts/e2e/scenarios/selftest-two-devices.test.ts`: a declared vault in a group of two devices, a run
      on one; the second holds no result or declaration (SC-010), the vault still syncs. (The log of the second device
      is not checked: a group device does not expose its data folder.)

## Phase 7: User Story 3 - checks run inside a real extension frame (P2)

**Goal**: the test extension runs the file stream checks of spec 109 in a real frame on every system, and the app reads its
results by the published contract.

**Independent Test**: on Windows or macOS, run the suite with the test extension: open, read ranges, play and seek a video,
refused addresses and close appear with outcomes from the real frame.

- [x] T045 [P] [US3] Write `src-tauri/src/selftest/extension_suite_tests.rs` first for the harvest of
      [contracts/test-extension.md](contracts/test-extension.md): valid rows are kept and labelled with the extension id and
      name; rows with an unknown outcome, over-long text, non-finite numbers are dropped and counted in `droppedRows` with
      the reason; at most 500 rows and 256 KiB per run and extension; after harvesting every buffer row of the run is
      deleted; text is never markup.
- [x] T046 [US3] Implement `extension_suite.rs` until T045 passes: the call of `selftest_run` per T006's decision, the raw read
      of the extension's `selftest_results_no_sync`, validation, storing into the core table with `source` set; a frame that
      does not start is a failed check with the reason, a call over its deadline is a failed check that says where it
      stopped, and the app's own suites still run (US3 scenarios 2 and 3).
      _Stage F1: `extension_suite.rs` holds the harvest, the validation and the run of one suite
      behind the trait `ExtensionBackend`, tested with a fake. Stage F2: `runner_extensions.rs` runs the suites of the
      extensions of a `RunPlan` after the app's own (a stop or developer mode off skips them, one skipped result per
      suite), records and counts what they deliver, shares one `HarvestBudget` across the suites of an extension, empties
      the extension's buffer only after its results are stored, and `Summary.dropped` keeps what the limits dropped, which
      the report shows as `droppedRows`. Stage F3: `extension_discovery.rs` finds the
      installed, enabled extensions that declare the tool `selftest_run` with the effect `read` and a `selftest.suites`
      block in the manifest; `extension_backend.rs` calls the tool through an `ExtensionTool` and a frame the way an agent's
      call does, and reads and deletes the extension's table on the raw connection; `selftest_start` takes the suites of an
      extension as `<extension id>/<suite id>` next to the app's. A row must name the suite that was called or one called before it
      in the run (a buffer that could not be read stays for the next suite). `extension_buffers.rs` deletes what a run left in
      the tables of extensions: all of it at the start of a vault session, a run's rows with Delete Run. The page does not list them yet (T050)._
- [x] T047 [P] [US3] The sources of the project's extension in `extensions/selftest/`: manifest with the tool `selftest_run`
      (`{ runId, suite, deadlineMs }` to `{ done, count }`), the metadata `selftest.suites`, a migration for its own
      `selftest_results_no_sync` table (extensions may own `_no_sync` tables, `extensions/sql/migrate_rules.rs`).
- [x] T048 [US3] The file stream suite of the extension: the same checks as
      `scripts/e2e/scenarios/extension-file-streams.test.ts` (open a stream, read ranges, play and seek a video, a refused
      address, close) written to its table; a `node --test` for the check ordering and result rows.
- [x] T049 [P] [US3] Build the extension into a signed `.xt` with a key from a public seed (ADR 0012) in CI, embed it as a
      resource (T007), and let `selftest_status` say which test extensions are installed.
      _Stage F4: the suite logic is in `extensions/selftest/suite.js` (tested by `node --test` in `check:selftest`),
      `main.js` wires it to the SDK and `build.sh` bundles it into the committed `app.js`. The files the suite streams
      are written by the app into `haex-selftest-<runId>` in the system temp folder and passed as `files` in the call
      (research A5); the first open asks the person like any read of an extension. `bundle_tests.rs` builds the signed
      `.xt` from the sources with the public seed and fails in CI when the embedded `selftest/bundle/selftest.xt` differs;
      `HAEX_WRITE_SELFTEST_BUNDLE=1` rewrites it. `selftest_status` lists the installed test extensions and their
      suites as `testExtensions`. CI does not rebuild `app.js` from `main.js`; `build.sh` pins its tools so a rebuild
      gives the same bytes._
- [x] T050 [US3] The page offers to install the project's extension through the normal install flow when none delivering
      suites is installed and says so; the suites of the app still run (FR-011); the extension's suites appear in
      `selftest_suites` once installed.
      _Stage F5: `BundleSource::SelfTest` hands the embedded bundle to `extension_install_preview` and
      `extension_install`, so `InstallDialog` checks it and asks for its permissions like for any bundle;
      `TestExtensionView.vue` offers it while `testExtensions` is empty. `selftest_suites` lists the suites of installed
      test extensions after the app's as `<extension id>/<suite id>` with their name and the extension's title, and the
      page shows an extension's results under that suite, not under the app's of the same name._
- [x] T051 [US3] Put the extension into the published vault in `build_test_vault.rs` (T016) and extend the fingerprint
      constant of T017.
      _Stage F5: `vault_builder.rs` installs the embedded bundle through `install` with every permission left to ask
      and a fixed install time; two builds still agree. `extension_device_status` joins `published::PER_DEVICE`: a
      device writes its row when it first starts the extension, so a run leaves the published vault recognisable.
      `published::CONTENT` is the new fingerprint._
- [x] T052 [P] [US3] e2e `scripts/e2e/scenarios/selftest-extension.test.ts` on Linux: a run with the extension, its checks in
      the report with the extension as source; a policy that blocks the frame gives a failed check with the reason (SC-002).
      _Stage F5: the blocked frame is the extension's file permission set to denied: `files.open` fails with the
      reason and what needs it is skipped. The scenario showed that a video does not play in a frame that was never
      drawn, so the host draws the window behind the active one for the self-test (contracts/test-extension.md), and
      that the page heard of the end before the one-run guard was free, so its start button stayed off._
- [x] T053 [US3] Seeded faults for SC-002 (a policy that blocks the frame, a file that cannot be opened, a stalled step): a
      test for each that the report names the failing check and a matching cause without running it again (FR-015).
      _Stage F5: `runner_fault_tests.rs`, one run per fault. The proof that nothing syncs names the tables that were
      written._

## Phase 8: User Story 7 - a person sends a report (P2)

**Blocked on spec 117 T035 (`report::scrub`) for T054.** If it has not landed, G waits; do not write a second rule set.

- [ ] T054 [P] [US7] Write `src-tauri/src/selftest/scrub_tests.rs` first: a report and its summary with the seeded home
      folder, user name, host name and network address on each system's path form pass through `report::scrub` and none of
      the strings is left (SC-012); the private report keeps the detail.
- [ ] T055 [US7] Implement `selftest/scrub.rs` as a thin call of `report::scrub` over the report's fields until T054 passes;
      `selftest_report_save` writes the scrubbed copy `<run_id>.public.json`.
- [ ] T056 [P] [US7] Write `src-tauri/src/selftest/submit_tests.rs` first for the public ticket (R13): the URL targets
      `https://github.com/haex-space/haex-vault/issues/new` with `title` and `body`, the body is the scrubbed summary of at
      most about 4 000 characters, `selftest_share_public` returns `{ url, text, file }` and opens nothing itself.
- [ ] T057 [P] [US7] In the same file, tests first for the seal (R14, SC-013): compress, encrypt under a random 256-bit key
      with ChaCha20-Poly1305, seal the key to the public key with NIP-44 using an ephemeral sender key; a test decrypts with
      the private key; without it nothing is readable; the body is `{v, ephemeralPubkey, wrappedKey, nonce, ciphertext}`
      and holds no identifying header or field; over 2 MiB the app offers to drop the log lines.
- [ ] T058 [US7] Implement `submit.rs` until T056 and T057 pass: the public link, the seal, the upload with `reqwest`
      (`Offline`, `Refused{reason}`, `TooLarge{max}` leave everything as it was, the receipt on `201`); against a local fake
      mailbox in the test; a report the person edited is sent as it is (US7 scenario 4).
- [ ] T059 [US7] The page for sending: `SubmitView.vue` shows the summary exactly as the link carries it and the file in full
      before the person opens the ticket, or the whole report before they confirm the private upload, the receipt or the
      reason; the private channel is disabled with the reason until the mailbox exists (contract: mailbox).
- [ ] T060 [US7] Record in [contracts/mailbox.md](contracts/mailbox.md) the endpoint and the project's public key once the
      server repository has them, with a pinned revision, and replace the disabled state; until then this task stays open
      and G merges without it.

## Phase 9: User Story 4 - the reports of several devices side by side (P3)

- [ ] T061 [P] [US4] Write `scripts/merge-selftest-reports.test.ts` first with fixtures: reports of two systems give one table
      with each check in a row and each device in a column (outcome and detail), a check one device did not run shows as
      absent, published and custom runs are separate column groups, a file that is not a report or is damaged is named and
      left out while the others merge (SC-005).
- [ ] T062 [US4] Write `scripts/merge-selftest-reports.ts` (Markdown and CSV output, schema version 1 only) until T061 passes
      and add `check:selftest-merge` to the CI frontend checks.

## Phase 10: Polish and close-out

- [ ] T063 [P] Write `docs/` section "Device self-test": how to open the test vault, declare a vault, run, save and send, and
      how to add a suite or an extension that delivers suites; link it from the developer documentation.
- [ ] T064 Run [quickstart.md](quickstart.md) on Linux, macOS, Windows and the Pixel: the published vault opens with the
      passphrase on each (SC-004), a full run ends within 15 minutes on a reference device (SC-001), a person who has not
      seen the project does it in 10 minutes (SC-006); merge the four reports (SC-005). Needs the devices and a person.
- [ ] T065 [P] Check the extension's own state against spec 112: the extension's result table is only a buffer, deleting all
      results clears the runs, the results and the report folder and leaves the protected state (SC-014), and `check:local-data` and the classification test pass.
- [ ] T066 Record the sizes, run times and the findings of T064 in `spec.md` ("Results") and tick the tasks.
