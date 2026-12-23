---
description: 'Task list for the message history (spec 117)'
---

# Tasks: Message history

**Input**: Design documents from `specs/117-message-history/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Included. The success criteria (SC-001, SC-003, SC-004, SC-005, SC-007) are tests, and the repository writes the
test before the code. Every test task comes before the task that makes it pass.

**Organization**: Tasks are grouped by user story so each story can be built and tested alone. US1 is the MVP. US5 waits
for spec 112 US2 (clarification of 2026-12-08).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no open dependency)
- **[Story]**: the user story of the spec (US1 to US5); setup, foundation and polish tasks carry none

## Notes for every task

- **Start every search with graphify** (`graphify query "<purpose>"` on `graphify-out/`), grep only to follow up.
- **Rust tests live in `*_tests.rs` beside the module**, declared with `#[cfg(test)] #[path = "x_tests.rs"] mod tests;`,
  never inline. Interface logic is tested with `node --test scripts/check-*.ts`, registered as a `check:*` script in
  `package.json`.
- **Build and test inside the memory scope**: `env -u CC -u CXX -u AR CARGO_TARGET_DIR=<main checkout>/src-tauri/target
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CMAKE_BUILD_PARALLEL_LEVEL=2 NUM_JOBS=1 systemd-run --user --scope -q -p
MemoryMax=10G -p MemorySwapMax=0 cargo test <filter> -j 1`, inside `nix develop`. Run only the targets you touched.
- **New `#[ts(export)]` types carry the prefix `MessageHistory`**; after `cargo test` run
  `sed -i -E "s/[[:space:]]+$//" src/types/bindings/*.ts`.
- **Every new text exists in `de` and `en`** (`src/i18n/locales/`), in the group `settings.messageHistory`. The product
  name in texts is "HaexVault". No `<…>` inside a message (vue-i18n refuses it).
- **Feedback**: errors only as toasts (`toast.error` with a fixed `id`), no inline status lines; only "Kopieren" gets a
  success toast (constitution `haex-vault-ui-feedback`).
- **Tests carry diagnostics**: an assertion names what it saw; the e2e scenario prints the listed entries when it fails.
- **No path of a person's machine in any committed file**; imports at the top; files below 500 lines.
- **Commits**: Conventional Commits in English, no trailer naming an assistant.

---

## Phase 1: Setup

**Purpose**: module skeletons and the table

- [x] T001 [P] Create `src-tauri/src/message_history/mod.rs` with the doc comment of the feature (spec 117, FR-002 to
      FR-008, research R3) and declare `pub mod message_history;` in `src-tauri/src/lib.rs`; sub-modules `store`, `merge`,
      `commands`, `notify`, `session` are added by the tasks that create them
- [x] T002 [P] Create `src-tauri/src/report/mod.rs` with the doc comment "personal details out and ticket drafts, shared
      by spec 111 FR-021 and spec 117 FR-010/FR-011" and declare `pub mod report;` in `src-tauri/src/lib.rs`
- [x] T003 [P] Write the migration `src-tauri/src/identity/migrations_message_history.rs` with
      `CREATE TABLE haex_message_history_no_sync (id TEXT PRIMARY KEY NOT NULL, vault_device_uuid TEXT NOT NULL, kind TEXT
NOT NULL, title TEXT NOT NULL, description TEXT, origin TEXT NOT NULL, first_at INTEGER NOT NULL, last_at INTEGER NOT
NULL, repeats INTEGER NOT NULL)` and `CREATE INDEX … ON haex_message_history_no_sync (vault_device_uuid, last_at)`
      (data-model.md); take the next free number after `0074_model_checks` at the time of writing (check
      `git log origin/main -- src-tauri/src/identity` first), register it in `src-tauri/src/identity/migrations.rs`, add
      the table to the table list of `src-tauri/src/identity/migrations_tests.rs`; `HAEX_TRIGGER_VERSION` stays; test in
      `src-tauri/src/identity/migrations_message_history_tests.rs` (table exists in a new vault and after migrating an
      older one; a write creates no sync change)
- [x] T004 Register the table in `src-tauri/src/local_data/registry.rs`: kind `message-history` (Vault, Clearable) with
      its loss text "the kept toasts of this device" in `de`/`en`, and the line
      `("haex_message_history_no_sync", "message-history")`; run the migrated-vault test
      (`src-tauri/src/identity/migrations_local_data_tests.rs`) until it passes (depends on T003)

---

## Phase 2: Foundation (blocks every story)

**Purpose**: the shared parts the reuse and UI lists of plan.md name as "Extended" or drawn out, with their callers,
before anything depends on them.

**⚠️ CRITICAL**: no user story starts before this phase is done.

- [x] T005 [P] Write `src-tauri/src/diagnostic_log/lines_tests.rs` first: every record `format_record`
      (`src-tauri/src/diagnostic_log/sink.rs:355`) can write parses back to the same time, level, origin and message
      (round trip, including a stack of several lines, a cut message with the cut mark, an origin with `::`); the `key` of a
      record is the same before and after the log rotates (`haex.log` becomes `haex.log.1`) and after a compaction, and
      two equal records of the same millisecond get different keys (`#n`); a line that
      cannot be parsed continues the record before it; such a line first in a file becomes a record with level `INFO` and
      origin `?`; files are read oldest first; the local time becomes Unix milliseconds with the device's time zone
      (research R5)
- [x] T006 Implement `src-tauri/src/diagnostic_log/lines.rs` (`LogRecord { at_ms, level, origin, message, key }`,
      `parse(text)`, `read_folder(folder) -> io::Result<Vec<LogRecord>>` using `rotation::files_oldest_first` and
      `SINK.flush_sync`; `key` = hash of the record's raw text plus `#n` for equal records of the same millisecond, data-model.md) until T005
      passes; declare it in
      `src-tauri/src/diagnostic_log/mod.rs`
- [x] T007 [P] Extend `src-tauri/src/extensions/logs.rs`: `LogEntry` gains `extension_id` (ts: `extensionId`); a new
      `read_all(q, device, since_ms, until_ms, limit)` reads every extension's entries of this device in a time window,
      newest first; `read` keeps its per-extension query; tests in the existing `src-tauri/src/extensions/logs_tests.rs` for `read_all` (two extensions, window bounds, other device excluded); update the callers
      `extension_logs_read` (`src-tauri/src/extensions/commands/manage.rs:174`) and `read_own` (`logs.rs:169`) and check
      `src/components/settings/extensions/ExtensionLogsView.vue` still type-checks with the new field
- [x] T008 [P] Write `src-tauri/src/message_history/notify_tests.rs` first: the first `appended()` after a quiet second
      sends at once; further calls within the second send exactly one event at its end; calls from several threads are
      safe (contracts/events.md)
- [x] T009 Implement `src-tauri/src/message_history/notify.rs` (one gate, emits `haex:message-history-appended` with no
      payload through an app handle set once at setup; without a handle it does nothing) until T008 passes
- [x] T010 Extend `DiagnosticSink` (`src-tauri/src/diagnostic_log/sink.rs:72`) with `on_appended(hook)` next to
      `on_unwritable`/`on_writable` (the first hook stays, it must not log), called after a successful append; test in
      `src-tauri/src/diagnostic_log/sink_tests.rs` (hook runs after a write, not while detached, not on a failed write);
      wire it to `message_history::notify::appended` where the other hooks are wired; if `sink.rs` would pass 500 lines,
      move the hooks into `src-tauri/src/diagnostic_log/sink/hooks.rs` first
- [x] T011 Call `message_history::notify::appended()` after a successful insert in `extensions::logs::write`
      (`src-tauri/src/extensions/logs.rs:110`), and take `created_at` inside the `write_blocking` closure instead of
      before it, so the insert order is the time order (research R7); extend the test in `logs_tests.rs` (depends on T007,
      T009)
- [x] T012 [P] Draw `SettingsLogEntry` out of `src/components/settings/extensions/ExtensionLogsView.vue:86-110` into
      `src/components/settings/LogEntry.vue` (props: `kind: 'error'|'warning'|'success'|'info'`, `levelLabel`, `at`,
      `origin?`, `title`, `text?`, `detail?`, `repeats?`, `clickable?`; emits `open`; kind always as text, colour only in
      addition; Enter opens when clickable; `data-testid="log-entry"`); move `ExtensionLogsView` onto it and keep its
      `data-testid="extension-log-entry"` by passing it through; add the component line of plan.md "UI Building Blocks"
      to `DESIGN.md` §4

**Checkpoint**: `cargo test diagnostic_log`, `cargo test extensions::logs` and `cargo test message_history::notify`
(each its own invocation, since `cargo test` takes one test filter) and `pnpm typecheck` pass; the extension log view
looks as before.

---

## Phase 3: User Story 1 – The person reads a toast they missed (Priority: P1) 🎯 MVP

**Goal**: every toast shown in an unlocked vault is kept and listed on "Meldungen", newest first, also after a restart.

**Independent Test**: show a success, a warning and an error toast, wait until they are gone, open "Meldungen": all three
are listed with time, kind and text; after a restart and unlock they are still there (quickstart M1, M4).

- [x] T013 [P] [US1] Write `src-tauri/src/message_history/store_tests.rs` first: upsert by `id` inserts and then
      replaces `kind`, `title`, `description`, `last_at`, `repeats`; an unknown `kind` is refused; texts longer than 8 KiB
      are cut with the 098 cut mark; "`repeats` and `last_at` only grow"; pruning deletes rows of this device "with
      `last_at` older than 30 days and rows beyond the newest 500" in one transaction and leaves other devices' rows;
      listing returns only this device's rows, newest first, with a cursor, and never a row older than 30 days even before
      it is pruned
- [x] T014 [US1] Implement `src-tauri/src/message_history/store.rs` (`upsert`, `prune(now)`, `list_window(device,
since, until, limit)`, `list_page(device, cursor, limit)`, `oldest(device)`) until T013 passes
- [x] T015 [P] [US1] Write `src-tauri/src/message_history/commands_tests.rs` (record part) first: `message_history_record`
      with the token of the attached vault session writes and prunes; with another or no token it writes nothing and
      returns `Ok(())`; it calls `notify::appended`; at the unlock pruning runs once, and the hourly prune deletes a row
      that passed 30 days while no toast was written (the timer is driven by a test clock); the token exists while the
      diagnostic sink is detached (log not attachable), so a record is still written then, and it is cleared at the close
- [x] T016 [US1] Implement `message_history_record` and the toast part of `message_history_list` (source `toast` only
      for now) in `src-tauri/src/message_history/commands.rs`, types `MessageHistoryToast`, `MessageHistoryEntry`,
      `MessageHistoryPage`, `MessageHistoryQuery`, `MessageHistoryCursor` as in contracts/commands.md; the token is
      the message history's own, made in `src-tauri/src/message_history/session.rs` at the unlock and cleared at the close
      (`src-tauri/src/instances/close.rs`, next to `diagnostic_log::end`), not the diagnostic sink's session, which is null
      when the log cannot be attached; add the command `message_history_session` and the event
      `haex:message-history-session` (contracts); prune once at the unlock and start the hourly prune timer from
      `src-tauri/src/instances/session_services.rs` (tracked session work, ended with the close); register the commands in
      `src-tauri/src/invoke_handler.rs` and `src-tauri/src/lib.rs` (until T015 passes)
- [x] T017 [P] [US1] Write `scripts/check-message-history.ts` first (node test, add `check:message-history` to
      `package.json`): type mapping `error`→error, `warning`→warning, `success`→success, `info`/`default`/`normal`/
      `message`→info; `loading` is not written until it turns into another type, and is written as info when dismissed
      while loading; a string title is kept, a function returning a string is called once, anything else is
      `[component]`; the same id gives the same entry id (upsert); same kind+title+description within 10 s raises
      `repeats` and `lastAt`; after 10 s it is a new entry; an `ext:<extensionId>:…` id takes the extension's name as
      origin; texts are cut with `messageText`/`MAX_TEXT` of `src/lib/diagnosticLog.ts`; nothing is produced while the
      session token is null
- [x] T018 [US1] Implement the pure recorder in `src/lib/messageHistory.ts` (no DOM global, no Tauri import) until T017
      passes
- [x] T019 [US1] Implement the plugin `src/plugins/messageHistory.client.ts`: in its own `effectScope`, call
      `useVueSonner()` from `vue-sonner` and watch `activeToasts` (and dismissals) into the recorder; take the session
      token from `message_history_session` and the event `haex:message-history-session` (not from the diagnostic log's
      status, which has no session when the log cannot be attached); origin = the title of the active tab of the focused window in `src/stores/windowManager.ts`; send with
      `invoke('message_history_record', …)`, dropping every failure silently (never `console.error`, never a toast:
      it would record itself)
- [x] T020 [US1] Give the extension host's in-window toasts an id that names the extension: in
      `src/composables/useExtensionHost.ts:162` use `ext:${extensionId}:${tag}` when tagged and
      `ext:${extensionId}:${crypto.randomUUID()}` otherwise, so the recorder can name it (research R4); the tag-replaces
      behaviour stays
- [x] T021 [US1] Add the location in `src/lib/settings/registry.ts`: `subView('general.messages', 'general/messages',
'general', { icon: 'lucide:message-square-warning', overviewRow: true, settingKeys: […] })` after `general.basic`,
      with search keywords (Meldungen, Fehler, Toast, Protokoll, Ticket, messages, errors, log); map it in
      `src/components/wm/appRoutes.ts` to `~/components/settings/MessageHistoryView.vue`; run `pnpm check:settings`
- [x] T022 [US1] Build `src/components/settings/MessageHistoryView.vue`: `SettingsGroup` with one `SettingsLogEntry` per
      entry (newest first), the shared loading state for the first page, the empty line, "Ältere laden" (`UiButton`),
      refresh on `haex:message-history-appended`: ask with `newerThan` 30 seconds before the newest entry, repeat with the
      last returned entry until `more` is false, merge by `(source, key)`, and load the newest page again above 1 000
      new entries (contracts/commands.md); a failed `message_history_list` is an error toast with
      the id `message-history-load`; `data-testid="message-history"`; texts in `settings.messageHistory` (`de`, `en`)
- [x] T023 [US1] Write the e2e scenario `scripts/e2e/scenarios/message-history.test.ts` (quickstart M1, M4): a wrong
      passphrase first (its toast must not be listed), unlock, cause a success, a warning and an error toast, wait until
      `errorToasts`/`successToasts` (`scripts/e2e/lib/toasts.ts`) are gone, open Settings → "Meldungen", assert all three
      with kind and text; restart the instance, unlock, assert they are still there; print the listed entries on failure

**Checkpoint**: US1 alone is the MVP: missed toasts can be read again.

---

## Phase 4: User Story 2 – What happened around a failure (Priority: P1)

**Goal**: the 098 log lines and the extension log entries stand in the same list; an entry opens with its neighbours.

**Independent Test**: a failed import shows the toast and, next to it, the log line with the cause; a backend warning
without a toast and an extension error are listed (quickstart M2).

- [x] T024 [P] [US2] Write `src-tauri/src/message_history/merge_tests.rs` first: toasts, log records and extension
      entries merge into one list ordered by `at` descending, then `source`, then `key`; the cursor pages without gaps or
      doubles; a `newerThan` read of 450 entries returns them in chunks of 200 (nearest first) with `more` until the last,
      none missing; an entry whose time is older than the page's newest entry but within 30 seconds is returned by the
      overlapping cursor, and a key that is read twice is merged once; kind mapping `ERROR`→error, `WARN`→warning, `INFO`/`DEBUG`→info, extension levels the same; only toasts
      are success; a log record's first line is `title`, the rest `text`; a log that cannot be read gives
      `logReadable: false` and still the toasts; neighbours are every source "from 10 seconds before to 10 seconds after
      it, at most 100", oldest first
- [x] T025 [US2] Implement `src-tauri/src/message_history/merge.rs` (pure over three iterators, no database) until T024
      passes
- [x] T026 [US2] Extend `message_history_list` to all three sources (log via `diagnostic_log::lines::read_folder` of the
      vault's log folder, extension entries via `extensions::logs::read_all` with extension names from the registry) and
      add `message_history_around` and `message_history_reach` in `src-tauri/src/message_history/commands.rs`; tests in
      `commands_tests.rs` with a temporary log folder and seeded rows; register both commands
- [x] T027 [P] [US2] Build `src/components/settings/MessageHistorySheet.vue` (`ShadcnSheet`): the entry's full text and
      stack (monospace for technical detail), "Kopieren" (`useClipboard({ legacy: true })`, success toast), and its
      neighbours from `message_history_around` as `SettingsLogEntry` rows with the entry itself marked; opening an entry
      in the view opens the sheet
- [x] T028 [US2] Show in `MessageHistoryView.vue` how far back each source reaches (`message_history_reach`) and, while
      "Protokoll" is "Standard", a `SettingsRow` with `to` → `general.basic` saying that "Ausführlich" writes more lines;
      when a page comes back with `logReadable: false`, one error toast with the id `message-history-log` at the change to unreadable, not on every refresh (the toast is itself kept and triggers a refresh)
- [x] T029 [US2] Extend `scripts/e2e/scenarios/message-history.test.ts` (quickstart M2): import the damaged legacy-format file of spec 098 T016 (a blob in the `title` column, built with the helpers of
      `src-tauri/tests/common/legacy_haex_vault_fixture.rs`), open the error toast's entry, assert the `WARN` line of
      `legacy_haex_vault` with its cause stands among its neighbours; let the test extension
      write an error to its log, assert it is listed with source extension and its name. Done with one deviation (operator decision
      2026-12-09): the e2e cannot pick a file in the system's dialog, so the log line next to the error toast is a
      `console.warn` of the window (a real `WARN` line with the origin `ui`); the damaged legacy import stays with the
      manual check M2

**Checkpoint**: US1 and US2 together answer "what happened".

---

## Phase 5: User Story 3 – Filter and search (Priority: P2)

**Goal**: narrow the list by kind, source and text.

**Independent Test**: with all kinds and sources present, each filter and the search narrow the list alone and together;
an empty result offers "Filter zurücksetzen" (quickstart M3).

- [x] T030 [P] [US3] Add filter cases to `src-tauri/src/message_history/merge_tests.rs` first: kinds (empty = all),
      sources (empty = all), text "contains, case ignored, over title, text and origin", all combined, with paging
      (kept in `merge_filter_tests.rs`, a child module of `merge_tests.rs`, for the 500-line limit)
- [x] T031 [US3] Implement the filters in `merge.rs` and pass `MessageHistoryQuery` through in `commands.rs` until T030
      passes; `limit` "clamped to 1…200"
- [x] T032 [P] [US3] Build `src/components/settings/MessageHistoryFilters.vue`: `SettingsMultiSelect` for kinds,
      `SettingsMultiSelect` for the source (toasts, log lines, extension logs; empty = all), `UiInput` with `prepend-icon` `Search` for the text (debounced); the filters live
      in a session-scoped store or `useState` so they survive leaving the page (US3 scenario 4)
- [x] T033 [US3] Wire the filters into `MessageHistoryView.vue`; an empty result shows the empty line with "Filter
      zurücksetzen"; add the filter steps to the e2e scenario

---

## Phase 6: User Story 4 – Open a bug ticket (Priority: P2)

**Goal**: from an entry, a scrubbed ticket draft, a public ticket link, a copy, and the security hint.

**Independent Test**: an error toast that holds seeded personal strings gives a preview without them; the public ticket
opens prefilled (quickstart M5, M6).

- [x] T034 [P] [US4] Write `src-tauri/src/report/scrub_tests.rs` first with seeded strings (SC-005): the home folder
      (Linux, macOS, Windows with `\` and `/`, Android app data path) becomes `~`; the user name as a word is removed,
      not inside other words and becomes `<user>`; host and device name become `<host>`; where two values overlap the
      longer one is replaced first; IPv4 and IPv6 addresses become `<address>`;
      e-mail addresses become `<email>`; MAC addresses (`:` and `-` separated) become `<address>`; each also URL-encoded;
      a user name and a host name of two characters (`ab`, `cd`) are removed from `ab-cd-error.log` but not from inside
      other words, and a name of one character is not searched for in running text but a path segment equal to it
      (`/srv/a/report.txt`, `C:\srv\a\x`) becomes `<user>`;
      the inputs are arguments (`ScrubValues`), so Windows cases run on Linux
- [x] T035 [US4] Implement `src-tauri/src/report/scrub.rs` (`ScrubValues::from_device()` using the platform's home
      folder, the account's user name, `hardware::hostname::suggested_alias()` and the sysinfo host name; `scrub(text,
&values)`) until T034 passes
- [x] T036 [P] [US4] Write `src-tauri/src/report/ticket_tests.rs` first: the draft holds title
      `[<kind>] <first 80 characters>`, environment (app version, build kind, architecture, OS name and version, log
      level; no device or vault name), the entry and its neighbours in a fenced block; every field is scrubbed; the link
      targets `https://github.com/haex-space/haex-vault/issues/new` with `title`, `body`, `labels=bug`, URL-encoded; when
      it "would be longer than 7 000 characters" the link carries environment and entry only, `shortened` is true, and
      the link is at most 7 000 characters after encoding, also for an entry with an 8 KiB description and for text that
      encodes to many bytes (the entry's text is cut with the mark, the full draft stays in `body`); the link's decoded
      `title` and `body` parameters equal `title` and `linkBody` (FR-010a), and `linkBody` equals `body` when not shortened;
      `securityLink` is the private vulnerability report URL
- [x] T037 [US4] Implement `src-tauri/src/report/ticket.rs` (environment from `marketplace::app_version()`,
      `cfg!(debug_assertions)`, `std::env::consts::ARCH`, `sysinfo::System::long_os_version()`; the repository address is
      one constant) until T036 passes; add `message_history_ticket` to `commands.rs` and register it
- [x] T038 [US4] Extend `MessageHistorySheet.vue` with "Ticket öffnen": the preview of `message_history_ticket` (what
      will be shared: `title` and `linkBody` in full, and `body` in full as the text for the clipboard when `shortened`;
      FR-010a), "Öffentliches Ticket" (`openUrl(link)`; when `shortened`, copy `body` first and say to paste it),
      "Kopieren" (same text as the preview), and the hint that a security finding never goes into a public ticket with
      the link to the private report (spec FR-012, research R10); texts in `de`/`en`

**Checkpoint**: a person goes from an error entry to a prefilled ticket form in three steps (SC-006).

---

## Phase 7: User Story 5 – Clear the history (Priority: P3)

**Goal**: "Verlauf leeren" deletes the kept toasts and empties the diagnostic log of this device.

**Independent Test**: fill, clear, confirm: the page is empty and stays empty after a restart; new toasts appear again
(quickstart M8, SC-007).

- [x] T039 [US5] Check that spec 112 US2 (T023/T024 of `specs/112-device-local-data/tasks.md`) is merged and that its
      deletion of the kind `diagnostic-log` makes the attached sink reopen its file; if not, stop and report
- [x] T040 [US5] Add "Verlauf leeren" to `MessageHistoryView.vue`: `ShadcnAlertDialog` naming the scope (kept toasts and
      diagnostic log of this device; extension logs stay) and that it is permanent; the destructive `UiButton` calls spec
      112's deletion for `message-history` and `diagnostic-log`; a failure is an error toast; the list reloads
- [x] T041 [US5] Extend the e2e scenario: clear, assert no toast and no log line from before the clearing is listed (the
      extension entry of T029 still is), restart, assert the same, show a toast, assert it is listed
      (built as its own scenario `message-history-clear.test.ts`, with the shared helpers in
      `scripts/e2e/lib/message-history.ts`, so neither scenario file passes the 500-line limit; T039 checked on main
      2026-12-13: `local_data_clear_all` deletes the confirmed kinds and `diagnostic_log::clear` (spec 112 T031) reopens
      the sink's file)

---

## Phase 8: Polish & cross-cutting

- [x] T042 [P] Measure SC-004: a test in `src-tauri/src/message_history/commands_measure_tests.rs` (ignored by default, run with
      `--ignored --release`) that fills 500 toasts and a 5 × 4 MiB log and times `message_history_list` with and without
      filters; record the numbers in research.md R5
- [x] T043 [P] Make the page reachable for agents only as reading: check `src/lib/actions/settingsActions.ts` and the
      catalog; no action may record, clear or open a ticket on behalf of an agent
      (none does; `scripts/check-message-history.ts` keeps it so)
- [x] T044 Run `pnpm typecheck`, `pnpm lint`, `pnpm check:message-history`, `pnpm check:settings`,
      `pnpm check:diagnostic-log`, the targeted `cargo test` filters and `cargo clippy` for the touched modules; prettier
      over the touched files
- [ ] T045 Manual quickstart M1–M9 of `specs/117-message-history/quickstart.md` on Linux and on the Android emulator (`haex-emulator` devShell); M5 on Windows if a
      machine is at hand, otherwise note it as open; switch on private vulnerability reporting in the repository before M6
      (operator)
- [x] T046 Set the status in `specs/117-message-history/spec.md` to "Done" when every task except the manual ones is merged, and list the open manual
      checks in the PR

---

## Dependencies & execution order

- **Setup (T001–T004)** → **Foundation (T005–T012)** → stories.
- **US1 (T013–T023)** needs the foundation only for `LogEntry.vue` (T012) and `notify` (T009).
- **US2 (T024–T029)** needs US1's commands and view, `lines.rs` (T006), `read_all` (T007), the sink hook (T010).
- **US3 (T030–T033)** needs US2's merge.
- **US4 (T034–T038)** needs US2's sheet (T027); `report` (T034–T037) can be built in parallel with US2/US3.
- **US5 (T039–T041)** needs spec 112 US2 merged.
- **Polish** after the stories it measures.

### Parallel opportunities

- Setup: T001, T002, T003 together.
- Foundation: T005, T007, T008, T012 together; T006, T009 after their tests; T010, T011 after T009.
- US1: T013, T015, T017 (tests) together; then T014, T016, T018; T019–T022 after them.
- US4: T034 and T036 together, also during US2/US3.

### Example: US1 in parallel

```text
Agent A: T013 → T014 (store)
Agent B: T015 → T016 (record command)      # after T014 compiles
Agent C: T017 → T018 (pure recorder)
then: T019, T020, T021, T022, T023
```

## Implementation strategy

1. **MVP**: Setup, Foundation, US1 → one PR series; missed toasts are readable again.
2. **US2** next (same priority): the cause next to the toast.
3. **US3**, then **US4** (with `report` shared for spec 111).
4. **US5** once spec 112 US2 is merged.

Suggested PRs: A = T001–T012, B = US1, C = US2, D = US3 + US4, E = US5, F = polish. Each PR stays under 1 000 lines
where possible; above it, trigger CodeRabbit and wait for it.
