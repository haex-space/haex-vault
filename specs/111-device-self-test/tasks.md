# Tasks: Device self-test

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/commands.md](contracts/commands.md), [contracts/report-schema.md](contracts/report-schema.md),
[contracts/test-extension.md](contracts/test-extension.md), [contracts/mailbox.md](contracts/mailbox.md),
[quickstart.md](quickstart.md)

**Where**: all in this repository (haex-vault) except the mailbox and its key pair, which are built in the server's
repository (task T063 is the hand-over). Paths are relative to the repository root.

**Depends on spec 112** ([../112-device-local-data/tasks.md](../112-device-local-data/tasks.md)): the registry of kinds
(112 T008-T009) before T012, and the compaction of a deletion (112 T024) before T031. T012 belongs to PR B so PR A does not wait for spec 112; until 112 lands, T012 and T031 are the only tasks that wait.

**Tests**: required (the constitution asks for tests with a behavior change). Written first and seen to fail. Rust tests
live in `*_tests.rs` files next to the module, never inline; frontend and script checks are `node --test` files.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Run every tool through `nix develop --command ...` from the checkout you work in; cargo through
`scripts/with-nix-host-bridge.sh`. Format every touched Markdown, JSON and TypeScript file with prettier from the
worktree's own directory before committing. Commits are Conventional Commits, English, short, with no tool attribution
lines. A pull request merges with rebase-merge or a merge commit, never squash. Each pull request is its own topic branch
in its own worktree. No touched file may end over 500 lines.

**Stories** (spec.md): US1 a person runs the self-test and gets a report (P1) · US2 it runs only in a test vault (P1) ·
US3 checks run inside a real extension frame (P2) · US4 reports of several devices are read side by side (P3) · US5
measurements are judged only on reference devices (P3) · US6 a person tests their own vault configuration (P2) · US7 a
person sends a report (P2).

## Pull requests

| PR  | Tasks           | Delivers                                                                                                   |
| --- | --------------- | ---------------------------------------------------------------------------------------------------------- |
| A   | T001-T018       | The tables, the engine, the gate, the declaration of own vaults (US6) and the first suite on a page        |
| B   | T012, T019-T034 | The app's own suites, the window checks, the report, the log, the proof that nothing syncs, deletion (US1) |
| C   | T035-T038       | Measurements and the reference device (US5)                                                                |
| D   | T039-T046       | The published test vault, its fingerprint, its refusals, the CI job and the ADR (US2)                      |
| E   | T047-T054       | The test extension: the contract, the host call, the bundle, the suite (US3)                               |
| F   | T055-T064       | Sharing a report: scrubbing, the public ticket, the private channel (US7)                                  |
| G   | T065-T067       | The merge script (US4)                                                                                     |
| H   | T068-T073       | Fault injection, the two-device proof, device runs, close-out                                              |

A first: everything needs the tables, the engine and the gate. B needs A. C, F and G need B (they read the report and the
results). D needs A (the gate) and can run beside B. E needs B and D (the published vault ships the extension). H is last.
The ADR (T039) goes into D, but its text may be reviewed first because the constitution check of the plan depends on it.

## Phase 1: Setup

- [ ] T001 Create the module `src-tauri/src/selftest/mod.rs` with the types `Outcome`, `Check`, `CheckResult`, `RunState`,
      `VaultKind` (`Published`, `Custom`) deriving `ts-rs` into `src/types/bindings/`, and register `mod selftest;` in
      `src-tauri/src/lib.rs` (plan, data-model.md).
- [ ] T002 [P] Add the i18n keys in `src/i18n/locales/en.json` and `src/i18n/locales/de.json`: the category "Entwickler"
      and its overview row, the page's headings and buttons, the refusal reasons, the declaration confirmation, the texts of
      each way to share and which fits which report (FR-023), the outcome names. A script check (T018) keeps both files in
      step.

## Phase 2: Foundational (blocks every story)

- [ ] T003 Write the failing migration test `src-tauri/src/identity/migrations_selftest_tests.rs`: the three tables exist,
      names end in `_no_sync`, `selftest_state_no_sync` accepts one row only, deleting a run cascades to its results, and
      none of the three is in any CRDT-tracked set (`sync/replica.rs` skips them).
- [ ] T004 Implement `src-tauri/src/identity/migrations_selftest.rs` and register it in
      `src-tauri/src/identity/migrations.rs` under the next free number (read `haex_migration_source`; 0073 is the last on
      `main` when this plan was written, spec 110 may add one first): the tables of data-model.md.
- [ ] T005 [P] Write the failing test `src-tauri/src/selftest/store_tests.rs`: insert a run and results in order, read them
      back, mark a run `interrupted`, delete a run and see its results go, the sizes per run.
- [ ] T006 Implement `src-tauri/src/selftest/store.rs` on the raw connection (`Database::with_connection`, as
      `storage/maintenance.rs`): runs, results, the state row, the size of a run from `dbstat`.
- [ ] T007 [P] Write the failing test `src-tauri/src/selftest/runner_tests.rs` for the engine of research R5: outcomes of
      all five kinds are recorded in order; a check whose dependency failed is skipped with that dependency as the reason; a
      check over its deadline fails with where it stopped; a failure does not stop independent checks; the developer-mode
      switch read off between checks stops the run with state `stopped`; a second start is refused while one runs (FR-019).
- [ ] T008 Implement `src-tauri/src/selftest/suite.rs` (the `Suite` and `Check` traits, a registry of suites) and
      `src-tauri/src/selftest/runner.rs` (the run guard, dependencies, `tokio::time::timeout` per check, the developer-mode
      read through `extensions::dev::mode`, events `selftest://progress` and `selftest://state`).
- [ ] T009 [P] Write the failing test `src-tauri/src/selftest/eligibility_tests.rs`: developer mode off → refused with the
      reason; on and the vault neither published nor declared → `Refused`; declared → `Declared`; a refused start reads and
      writes nothing (hash of the vault file and its `-wal` before and after, SC-003).
- [ ] T010 Implement `src-tauri/src/selftest/eligibility.rs`: `Eligibility::{Published, Declared, Refused(reason)}`, the one
      function every start calls first (research R1). `Published` is not yet produced here; T040 adds it. It also provides `require_developer_mode()`, which every command of `commands.rs` calls first (FR-006); test that each command is refused with developer mode off.
- [ ] T011 Add the logging of a run in `src-tauri/src/selftest/runner.rs`: every step through `log` with target `selftest`
      and `selftest[run=<id>]`, the level raised to verbose through the row of `haex_diagnostic_log_no_sync` for the run and
      restored at the end, the previous level kept in `selftest_state_no_sync` (research R9); test in
      `src-tauri/src/selftest/runner_tests.rs` that the level is back after a normal run and after a stopped run.
- [ ] T012 Register the kind `self-test` in the registry of spec 112 (`src-tauri/src/local_data/registry.rs`): the three
      tables and the folders `LocalFolder::SelfTestReports` and `SelfTestScratch`, clearable, with its loss text (needs 112
      T008-T009). Extend 112's classification test fixture so the new tables are covered.
- [ ] T013 [P] Write the failing test `src-tauri/src/selftest/cleanup_tests.rs`: a run left in `running` becomes
      `interrupted` at the next start, scratch folders of runs are removed, the stored log level is restored, and buffer rows that interrupted runs left in extensions' result tables are removed (research R19).
- [ ] T014 Implement `src-tauri/src/selftest/cleanup.rs` and call it once at the session start beside
      `storage::maintenance` (find the call in `instances/open.rs`); it never fails the open (log only).

## Phase 3: User Story 6 - A person tests their own vault configuration (P2) - PR A

**Goal**: Any vault, a syncing one included, can be declared a test vault; the declaration lives in the vault file in a
table that does not sync.

**Independent Test**: Declare a vault, check the banner and that `Eligibility::Declared` follows; undeclare it; copy the
vault file and open the copy: still declared.

- [ ] T015 [US6] Write the failing test `src-tauri/src/selftest/declaration_tests.rs`: declare stores the row and the time,
      undeclare clears it, a file copy of the vault keeps it, the row is in no synced table; declaring requires developer
      mode; undeclaring the published vault is refused (FR-009, once T040 exists).
- [ ] T016 [US6] Implement `src-tauri/src/selftest/declaration.rs` and the commands `selftest_status`, `selftest_declare`,
      `selftest_undeclare` in `src-tauri/src/selftest/commands.rs`, registered in `src-tauri/src/lib.rs`
      ([contracts/commands.md](contracts/commands.md)); the commands are guardrails, no catalog action exists for them. The commands call `require_developer_mode()` (T010).
- [ ] T017 [US6] The developer category: `developer` in `SettingsCategoryId` of `src/lib/settings/registry.ts` shown only
      while developer mode is on (read through `src/composables/useExtensionHost.ts`), its overview row, and the page
      `src/components/settings/developer/SelfTestView.vue` with the declaration card (what the self-test does, the
      confirmation of FR-007, the banner of a test vault, undeclare); extend the settings registry test
      (`scripts/check-settings-registry.ts` or the test that covers `registry.ts`) so the category appears and disappears
      with the mode. Find the existing test of `src/lib/settings/registry.ts` first (`git grep -l "settings/registry" scripts src`) and extend that one.
- [ ] T018 [P] [US6] `scripts/check-selftest-texts.ts`: every outcome, refusal reason and heading key exists in both locale
      files; add it to the check chain the other `scripts/check-*.ts` use.

**Checkpoint (PR A)**: `cargo test --lib selftest` passes; on a real vault the category appears with developer mode, the
declaration works, and a start in an undeclared vault is refused. The engine has no suite yet; B adds them.

## Phase 4: User Story 1 - A person runs the self-test and gets a report (P1) - PR B

**Goal**: One tap runs the app's own suites without further input and ends with a report on the page and as a file.

**Independent Test**: In a declared vault with developer mode on, start a run: every check ends in one of the outcomes, the
report names the device and holds the log lines, the file holds the same results as the page, and the sync digest is equal
before and after.

- [ ] T019 [US1] Write the failing test `src-tauri/src/selftest/suites_platform_tests.rs`: the platform suite's checks
      are the probe's steps (`encrypted_vectors`, `all_files`, `speech_detection` under its feature) with `ok` mapped to
      `Passed`/`Failed` and `detail` kept; a system without free paths reports `all-files` as not applicable only where the
      probe says so (FR-012).
- [ ] T020 [US1] Move the steps' bodies out of `src-tauri/src/platform_probe.rs` into
      `src-tauri/src/selftest/suites/platform.rs` and `.../vectors.rs`; `platform_probe.rs` calls them and keeps its CI
      behavior (`HAEX_PROBE`, `exit_code`, `platform_probe_tests.rs` stay green unchanged).
- [ ] T021 [P] [US1] Write the failing test `src-tauri/src/selftest/suites_files_tests.rs`: open, read at offsets, a link
      swap on Unix, the refusal on a system without free paths, too little free space skips with the reason and the free
      space (edge case), the scratch folder is removed at the end.
- [ ] T022 [US1] Implement `src-tauri/src/selftest/suites/files.rs` over `files::streaming_open` and
      `extensions::fs::streams::open_verified` (the functions of spec 109), writing only under
      `LocalFolder::SelfTestScratch` (112), and `suites/media.rs` for the media server's range requests and tokens, and
      `suites/memory.rs` for the app's resident memory around a big read as a measurement (judged in C). The memory suite skips with the reason and the free space when the device cannot hold the 2 GiB file, as the files suite does.
- [ ] T023 [US1] Window checks: `src-tauri/src/selftest/window_checks.rs` emits `selftest://window-checks` with the ids to run, `src/lib/selftestWindow.ts` runs the steps of `src/lib/platformProbe*.ts` that work in a release build and answers with `selftest_window_steps`. Which steps run where is fixed by research R6: the loopback fetch and the media steps run in the window against the media server (the shipped policy of `tauri.conf.json` already allows `127.0.0.1`); the probe's own server, its `/__frame` page and its policy patch exist only with the feature `platform-probe`, so the frame step is not a window check of the suite and is replaced by the test extension (US3). A check that gets no answer fails with where it stopped (edge case "a stall in the web view"). Test in `window_checks_tests.rs` with a fake window, and a test that a build without the feature `platform-probe` still lists and runs these window checks.
- [ ] T024 [P] [US1] Write the failing test `src-tauri/src/selftest/report_tests.rs`: the report has the fields of
      [contracts/report-schema.md](contracts/report-schema.md), the environment fields are present on every run (SC-007),
      the summary counts match the results, the text rendering lists failed checks with `tried` and `detail` first, and a
      vault seeded with known secrets leaves none of them in the report or its log lines (SC-011).
- [ ] T025 [US1] Implement `src-tauri/src/selftest/report.rs`: typed structs, the environment from `sysinfo` and
      `hardware/` and the web view's user agent, the log lines of the run read through
      `diagnostic_log::rotation::files_oldest_first` between the run's start and end (research R9, R11), the JSON and the
      text rendering.
- [ ] T026 [P] [US1] Write the failing test `src-tauri/src/selftest/sync_digest_tests.rs`: a run in a vault with pending CRDT
      changes leaves the digest equal; a deliberately introduced write to a synced table by a check makes it differ
      (FR-008, SC-009).
- [ ] T027 [US1] Implement `src-tauri/src/selftest/sync_digest.rs`: first read `sync/replica.rs` and haex-crdt to name the
      tables the replica reads for outbound changes (the dirty-table set, the write log, the progress vectors), then a
      digest over exactly those; the runner takes it before and after and fails the run, naming the difference, when it
      changes (research R10).
- [ ] T028 [US1] Commands `selftest_suites`, `selftest_start`, `selftest_stop`, `selftest_window_steps`, `selftest_runs`,
      `selftest_run`, `selftest_report_save` in `src-tauri/src/selftest/commands.rs`; the start calls
      `eligibility::check` first and holds the run guard; saving writes `<run>.json` and `.txt` into
      `LocalFolder::SelfTestReports` and reveals it (desktop) or shares it (Android) as `diagnostic_log_share` does.
- [ ] T029 [US1] The run page `src/components/settings/developer/RunView.vue` (suites and checks listed, start, results as they
      arrive from `selftest://progress`, a failure shows `tried` and `detail`, stop) and `ReportView.vue` (environment,
      summary, save); pure logic in `src/lib/selftest.ts` with `src/lib/selftest.test.ts` (grouping, summary, ordering).
- [ ] T030 [US1] A run in a declared vault produces a complete report: e2e scenario
      `scripts/e2e/scenarios/selftest-run.test.ts` (Linux and the Android emulator; the harness has no Windows or macOS) that
      declares the vault, runs the app's suites, and checks the five outcomes, the environment, the log lines and the equal
      sync digest.
- [ ] T031 [US1] Deleting results (FR-024, needs 112 T024): `selftest_delete_run` removes a run's rows and files and calls the
      compaction of the registry; deleting all is `local_data_clear("self-test")`. Test in
      `src-tauri/src/selftest/delete_tests.rs`: the run is gone from the page and the file, matching rows in an extension's buffer are gone too, the other runs and the diagnostic
      log are unchanged (US1 scenario 5, SC-014). The test reuses the marker search of spec 112 T023: a marker written into a result of the run is found in the vault file and its `-wal` before the deletion and in none after it (SC-014).
- [ ] T032 [P] [US1] The list of saved runs with the space each takes and the two delete buttons with their confirmations in
      `src/components/settings/developer/RunsView.vue`; texts in both locale files.
- [ ] T033 [P] [US1] The probe's own tests must stay green after the move of T020: run `src-tauri/src/platform_probe_tests.rs` and `scripts/check-platform-probe.ts` unchanged, and compare the JSON line of the Linux probe job with an earlier run of the same job (same step names, same outcomes). The move changes no result.
- [ ] T034 [US1] Run the whole of A and B on the Linux machine and the Pixel (`adb`): record the first run's report in
      `specs/111-device-self-test/quickstart.md` ("First runs") as a named check.

**Checkpoint (PR B)**: a person starts a run in a declared vault and has a complete report on the page and as a file; the
digest is equal; deleting works.

## Phase 5: User Story 5 - Measurements, judged only on reference devices (P3) - PR C

**Goal**: A measurement is a value with its target, counted as passed or failed only on a reference device.

**Independent Test**: The same slow measurement forced on a device that is not marked and on one that is: information on
the first, failed on the second.

- [ ] T035 [US5] Write the failing test `src-tauri/src/selftest/measurement_tests.rs`: a measurement over its target on a
      non-reference device is `Measurement` with `judged: false` and does not fail the run; on a reference device it is
      `Failed` with value and target (SC-008, FR-016).
- [ ] T036 [US5] Implement the judging in `src-tauri/src/selftest/runner.rs` and `selftest_set_reference` in
      `src-tauri/src/selftest/commands.rs`, the mark stored in `selftest_state_no_sync`. `selftest_set_reference` calls `require_developer_mode()` (T010).
- [ ] T037 [P] [US5] Turn the memory growth of `suites/memory.rs` and the stream timings of spec 109 (SC-001, SC-002) into
      measurements with their targets from that spec (64 MiB, 2 s, 1 s). The measurements needing a 2 GiB or 1 GB file skip with the reason and the free space when the device cannot hold it (edge case).
- [ ] T038 [P] [US5] The reference-device switch with its confirmation on the page in
      `src/components/settings/developer/SelfTestView.vue`, and "information, not judged" in the result rows.

## Phase 6: User Story 2 - The self-test runs only in a test vault (P1) - PR D

**Goal**: The published test vault exists, is recognised by identity and fingerprint, never syncs, links or shares, and an
ordinary vault is refused.

**Independent Test**: Open the published vault: the banner shows, its entries are the known ones, sync, link and share are
refused. Open an ordinary vault and try to start: refused, file unchanged.

- [ ] T039 [US2] Write `docs/adr/0030-public-test-vault-passphrase.md` (status proposed, following ADR 0012): the published
      test vault has a public passphrase that protects nothing; the vault file is never committed but built and published as
      a release asset; the passphrase and seed are documented test values; the principle of the constitution it concerns
      and why it holds. Review gate: this ADR is a condition of the constitution check in the plan.
- [ ] T040 [US2] Write the failing test `src-tauri/src/selftest/published_tests.rs`: a vault built by the build script is
      recognised (`Eligibility::Published`); a copy with one entry changed is not (its content fingerprint differs); a copy
      with another identity is not; the fingerprint is the same on two builds of the same seed (determinism); the fingerprint
      ignores the tables that do not sync and the per-device tables (research R2). Also test that the fingerprint stays the same after the vault is opened, a run is done, it is closed and it is opened on another installation (opening may add per-device rows), and that the list of tables the fingerprint ignores is derived from the schema (every `_no_sync` table and the per-device tables of `known_devices` kind), not kept by hand.
- [ ] T041 [US2] Implement `src-tauri/src/selftest/published.rs`: the identity constant, the canonical dump and its SHA-256,
      the check at the unlock, and the flag `AppState::published_test_vault`; `eligibility.rs` returns `Published` for it. At the start and at the end of a run the runner checks the fingerprint again (research R19): a difference is a failed check and makes the next start refuse; test in `published_tests.rs` with an entry changed between the two checks.
- [ ] T042 [US2] Write the failing test in `src-tauri/src/selftest/published_tests.rs` (refusals): with the flag set, the sync
      endpoint does not start, the link commands, the share commands of files and contacts refuse, and no connection is
      opened (SC-004). First inventory the entry points (`instances/session_services.rs`, `instances/link_vault.rs`,
      `sync/connection_commands.rs`, the file-share and contact-share commands) and write the list at the top of the test;
      a new entry point not on the list is a review question.
- [ ] T043 [US2] Implement the refusals at those entry points with one helper `selftest::published::refuse_if_published()`,
      and the banner "Test vault" (the existing app header pattern) shown for published and declared vaults.
- [ ] T044 [US2] `src-tauri/examples/build_test_vault.rs`: builds the vault from a public seed (identity, device names, the
      known entries with documented values, the passphrase), prints the content fingerprint, installs the test extension
      bundle when it exists (E fills it in); `docs/` gets the entry list and the passphrase as a test value.
- [ ] T045 [US2] A CI job `test-vault` in `.github/workflows/ci.yml` (switch to the account with workflow scope as the memory
      file says): builds the vault, checks the fingerprint equals the constant, opens it on Linux and checks the entries, and
      uploads it as an artifact; the release workflow attaches it. Opening on Windows, macOS and Android is a named check of
      T071 (SC-004).
- [ ] T046 [US2] Test `src-tauri/src/selftest/eligibility_tests.rs` extended: an ordinary vault with developer mode on is
      refused with the reason and the file hash is unchanged; the published vault cannot be undeclared (FR-009).

**Checkpoint (PR D)**: the published vault builds deterministically, is recognised, and refuses sync, link and share.

## Phase 7: User Story 3 - Checks run inside a real extension frame (P2) - PR E

**Goal**: A test extension runs the file-stream checks in its real frame and the app puts the results in the report.

**Independent Test**: On Windows or macOS run the suite with the test extension: the stream checks of spec 109 appear with
outcomes from the real frame; with the frame blocked the report says so and the app's suites still run.

- [ ] T047 [US3] Read `src-tauri/src/extensions/agent_tools/tool.rs`, `frame_request.rs` and `slot.rs`, and write the result
      into `research.md` R7: whether a host-initiated call of an extension tool passes the registry without the agent's
      per-call gate; if it does not, add a host caller with the same deadline and window handling. Test in
      `src-tauri/src/extensions/agent_tools/tool_tests.rs` that the host call needs no prompt and an agent call still does.
- [ ] T048 [US3] Write the failing test `src-tauri/src/selftest/extension_suite_tests.rs`: rows are validated against
      [contracts/test-extension.md](contracts/test-extension.md) (unknown outcome, over-long text, NaN, more than 500 rows or
      256 KiB are dropped and counted in `droppedRows` with the reason); results carry the extension's id and name; text with
      markup stays text; a frame that does not start is one failed check with the host's reason and the app's suites still
      run (US3 scenario 2); a stalled call fails at its deadline (scenario 3); after harvesting, the extension's table holds no row of the run.
- [ ] T049 [US3] Implement `src-tauri/src/selftest/extension_suite.rs`: find installed extensions that declare the tool
      `selftest.run` and the table, call the tool per suite, read the rows by the raw connection, validate, store with
      `source`, then delete every buffer row of the run from the extension's table, valid or not (research R8; contract step 4).
- [ ] T050 [US3] The extension: `extensions/selftest/` with the manifest (tool, the table migration, the suite list), the
      frame page and the checks of `scripts/e2e/scenarios/extension-file-streams.test.ts` ported to run inside the frame
      (open a stream, read ranges, play and seek a video, a refused address, close), writing its rows into
      `selftest_results_no_sync`.
- [ ] T051 [US3] Build and sign the bundle with a key from a public seed (the ADR 0012 pattern; the seed text says tests only)
      into `src-tauri/tests/fixtures/` style `selftest.xt`, a build script `scripts/build-selftest-extension.ts`, and embed it
      as a resource of the app; offer to install it from the page through the normal install flow when no extension that
      delivers suites is installed (FR-011).
- [ ] T052 [P] [US3] The page lists the extension's suites before a run, says so and offers the install when none is installed,
      and labels each result with the extension (`src/components/settings/developer/RunView.vue`). Add an eslint override `vue/no-v-html: error` for `src/components/settings/developer/` in `eslint.config.mjs`, so text delivered by an extension can only be rendered as text.
- [ ] T053 [US3] e2e scenario `scripts/e2e/scenarios/selftest-extension.test.ts`: install the bundle, run its suite in the
      real frame, check the results reach the report; a second scenario with a frame policy that blocks the frame
      (US3 scenario 2).
- [ ] T054 [US3] Install the bundle in the published vault build (T044). The install writes synced rows too (`extensions`, `extension_bundles`, `extension_permissions`, `extension_limits`; migration 0023), so they are part of the content fingerprint: a change of the bundle changes the fingerprint and the constant in the app, and the CI check of T045 fails until the constant is updated. Add the update step to `docs/` (build, copy the printed constant), and test that the published vault with the extension installed is recognised.
      **Checkpoint (PR E)**: the extension's checks appear in the report on Linux in the e2e scenario; the same run on Windows and
      macOS is a named check of T071.

## Phase 8: User Story 7 - A person sends a report (P2) - PR F

**Goal**: A report leaves the device only by the person's choice: a public ticket with a scrubbed summary, or an encrypted
upload to the project's mailbox.

**Independent Test**: With a failed check, the public ticket carries none of a set of seeded personal strings; the private
report cannot be read without the project's key.

- [ ] T055 [US7] Write the failing test `src-tauri/src/selftest/scrub_tests.rs`: the home folder, user name, host name and
      network addresses (IPv4, IPv6, MAC) are replaced by `<home>`, `<user>`, `<host>`, `<ip>`; longest match first;
      case-insensitive on Windows paths; run it with the strings seeded for the current system (SC-012); the private
      report keeps the detail.
- [ ] T056 [US7] Implement `src-tauri/src/selftest/scrub.rs` (research R12) using `dirs::home_dir`, `hardware/hostname.rs`
      and the user name of the process.
- [ ] T057 [US7] Write the failing test `src-tauri/src/selftest/submit_public_tests.rs`: the link has `title` and `body`
      query parameters, the body is the scrubbed summary and at most about 4 000 characters, nothing is opened until the
      command is called a second time with the person's confirmation, and no network request is made (FR-020, FR-021).
- [ ] T058 [US7] Implement `selftest_share_public` in `src-tauri/src/selftest/submit.rs`: builds the scrubbed summary, the link
      to `https://github.com/haex-space/haex-vault/issues/new`, saves the scrubbed file, returns `{url, text, file}`, and the
      page opens `url` with `tauri-plugin-opener` after showing `text` and the file's place. `selftest_share_public` and `selftest_submit_private` call `require_developer_mode()` (T010).
- [ ] T059 [US7] Write the failing test `src-tauri/src/selftest/submit_private_tests.rs`: a sealed report decrypts with the
      project's private key (a test key pair) and not without it; a different report gives a different ephemeral key and
      nonce; the body has the fields of [contracts/mailbox.md](contracts/mailbox.md) and none that names the person, vault or
      device; too large returns `TooLarge`; offline and a refusing server leave nothing sent and the report saved (US7
      scenario 3).
- [ ] T060 [US7] Implement the seal and the upload in `src-tauri/src/selftest/submit.rs`: gzip (`flate2`), a random key and
      ChaCha20-Poly1305 (`chacha20poly1305`), the key sealed with NIP-44 to a constant public key (`nostr` with `nip44`), one
      `reqwest` POST, the receipt (research R14). The public key and the endpoint are constants in
      `src-tauri/src/selftest/mailbox.rs`; while the endpoint constant is unset, `selftest_status` reports the private channel
      as unavailable with the reason and the page disables it.
- [ ] T061 [US7] The share page `src/components/settings/developer/SubmitView.vue`: which way fits which report (FR-023, a
      security finding is never a public ticket), what will leave the device shown before it does, the confirmation, the
      receipt or the reason nothing was sent; tests of the texts in `src/lib/selftest.test.ts`. When the report is larger than the mailbox accepts, the page says so and offers to send it without the log lines or to save it (edge case).
- [ ] T062 [P] [US7] A seeded-secrets check for the public path in `scripts/e2e/scenarios/selftest-run.test.ts`: the
      prefilled summary and the saved public file hold none of the seeded personal strings on Linux and the emulator;
      Windows and macOS run it as part of T071.
- [ ] T063 [P] [US7] Document the contract for the server's repository: copy [contracts/mailbox.md](contracts/mailbox.md)
      into an issue there (the body states the pinned revision of this repository) and link it from `research.md` R14.
- [ ] T064 [US7] When the mailbox exists: set the endpoint and public key constants, run the sealed upload against it from
      the Linux machine, check that the server stores ciphertext only (SC-013). Until then this task stays open and the
      private channel stays disabled in the page.

**Checkpoint (PR F)**: public ticket and file work offline-first; the private channel is complete on the app side.

## Phase 9: User Story 4 - Reports of several devices side by side (P3) - PR G

**Goal**: One command merges the saved reports into a table, each check a row and each device a column.

**Independent Test**: Merge the reports of two systems: one table, a check only one device ran shows as absent for the other;
a damaged file is named and left out.

- [ ] T065 [US4] Write the failing test `scripts/merge-selftest-reports.test.ts` with fixtures in
      `scripts/fixtures/selftest/`: two devices, a check present on one only, a published and a custom run kept apart, a
      file that is not a report and a damaged file named and skipped while the rest merges (FR-017, SC-005).
- [ ] T066 [US4] Implement `scripts/merge-selftest-reports.ts` (reads schema 1 only; Markdown and CSV out; columns by
      system, model and vault kind) and add `node --test` for it to the script checks CI runs.
- [ ] T067 [P] [US4] Merge the reports of the four systems from T071 once they exist and keep the table in `quickstart.md`.

## Phase 10: Polish and close-out - PR H

- [ ] T068 Fault injection (SC-002): a table of faults introduced on purpose in
      `src-tauri/src/selftest/fault_tests.rs` and `scripts/e2e/scenarios/selftest-faults.test.ts` (a policy that blocks the
      frame, a file that cannot be opened, a stalled step): for each, the report names the failing check and a cause that
      matches, without a second run.
- [ ] T069 Two devices (SC-010): e2e scenario with a group of two vaults, one declared and syncing; after a run the second holds
      no result, log line or declaration, the changes waiting to be sent are the same before and after (SC-009).
- [ ] T070 [P] Interruption (edge case): kill the app during a run in the scenario, restart, and check the scratch folder is
      gone, the run is `interrupted`, the log level is restored and the published vault's fingerprint is unchanged.
- [ ] T071 Real-device runs: open the published vault on Linux, macOS, Windows and the Pixel with the published passphrase,
      check the entries and the refusals (SC-004), run the suite with the extension, save the reports, merge them (T067), and
      record the result per system in `spec.md` ("Results") as named checks; SC-006 by a person who has not seen the project,
      timed. Record the total duration of each full run in the report of the reference device and compare it with the 15 minutes of SC-001.
- [ ] T072 [P] Add the developer-page section to the developer documentation and a row to `plans/README.md`; update
      `specs/109-extension-file-streaming/tasks.md` where its hand checks (T025, T028 and the real frame on Windows and
      macOS) are now covered by the suite.
- [ ] T073 Close the open points of `research.md` ("Open points for the tasks") with what the tasks found.

## Dependencies and order

```text
T001-T002 → T003-T014 → T015-T018 (PR A) → T019-T034 (PR B) → T035-T038 (PR C)
                  │                              │       └──→ T055-T064 (PR F), T065-T067 (PR G)
                  └──→ T039-T046 (PR D) ──┬──────┴──→ T047-T054 (PR E) → T068-T073 (PR H)
```

Parallel inside a phase: T005, T007, T009 together; T013 with T011; T018 with T016; T021, T024, T026 together; T032 and T033
beside T029; T037 and T038 together; T052 with T051; T062, T063 beside T061; T067 with T066; T070 with T068.

## Implementation strategy

PR A is the smallest useful step: the gate, the declaration and the engine, with the page. PR B makes the point of the spec
(a run and a report) and carries the guarantee that nothing syncs. C, D and G are short and independent. E gives the real
frame on Windows and macOS, which is why the spec exists. F makes the report useful to the maintainers; its private half
waits for the server. H is evidence on real devices, not code.
