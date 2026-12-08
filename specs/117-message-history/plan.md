# Implementation Plan: Message history

**Branch**: `spec/116-message-history` | **Date**: 2026-12-08 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/117-message-history/spec.md`

## Summary

A settings page "Meldungen" lists, in one list ordered by time, every toast the app showed in the unlocked vault, the
lines of the vault's diagnostic log (spec 098) and the log entries of the extensions (spec 017 US5), with filters, a
search, the entries around each one and a bug ticket draft. A client plugin sees every toast through `vue-sonner`'s
public `useVueSonner()` without touching a call site and writes it, with a vault session token of its own, into a new
`_no_sync` table of the encrypted vault (a toast text may hold vault content, which the plain log must not). The log
lines and extension entries are read where they are; one backend command merges and filters all three. The ticket draft
removes personal details through a module shared with spec 111 and opens the repository's issue form. "Verlauf leeren"
uses spec 112's deletion and comes after spec 112 US2. The approach and its alternatives are in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (the `haex` crate), TypeScript with Vue 3 / Nuxt 4 for the interface.

**Primary Dependencies**: `vue-sonner` ^2.0.9 (present; `useVueSonner`), `@tauri-apps/plugin-opener` (present; `openUrl`),
`@vueuse/core` (present; `useClipboard`), `sysinfo` (present; OS version), `jiff` (present; local time of log lines). No
new dependency.

**Storage**: one new `_no_sync` table `haex_message_history_no_sync` in the vault (one migration); the 098 log files and
`extension_logs_no_sync` are read only.

**Testing**: `cargo test` with tests in `*_tests.rs` beside each module (store, merge, lines round-trip against
`format_record`, scrub with seeded personal strings, ticket link length, notify throttle, migrated-vault registry test);
`node --test` checks (`scripts/check-message-history.ts`, as `check:diagnostic-log`) for the pure `src/lib/messageHistory.ts`; one e2e scenario (`scripts/e2e/scenarios/`) for M1/M2 with
diagnostics in its output (rule: tests carry diagnostics); manual quickstart for the ticket link and Android.

**Target Platform**: Linux, macOS, Windows, Android. iOS deferred (no Apple licence).

**Project Type**: desktop and mobile app (Tauri 2 with a Nuxt interface).

**Performance Goals**: SC-004: the page opens and filters 500 toasts plus the largest 098 log (5 × 4 MiB) in under one
second on the slowest supported device; a toast costs one IPC call and one small transaction.

**Constraints**: nothing kept before the unlock; no vault content in the plain log; recording never throws into the code
that toasted and never toasts its own failure; every file under 500 lines.

**Scale/Scope**: at most 500 kept toasts per device and vault; one page, one sheet, one dialog; about 13 new files.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

Spec Kit constitution (`.specify/memory/constitution.md`, v1.4.0) and the spaex constitution (`.spaex/constitution.md`):

| Principle                                         | Result                                                                                                                                  |
| ------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                              | Pass. No key material; the runtime concern (no secret on the page or in a ticket) is FR-013 and SC-005.                                 |
| II. No local absolute paths in versioned config   | Pass. Paths come from the vault's folder and the platform at run time; tests use temporary folders and seeded strings.                  |
| III–V. Identity, pinned revisions, opt-in sources | Pass. Not touched; no new dependency.                                                                                                   |
| VI. Self-modifying instructions review-gated      | Pass. No instruction file changes. DESIGN.md gains one component line (reviewed in the PR).                                             |
| VII. Relay unavailability never blocks local work | Pass. Local only; the ticket link opens a browser and needs no relay.                                                                   |
| VIII. No concealment instructions                 | Pass.                                                                                                                                   |
| `haex-vault-ui-feedback`                          | Pass. Load errors are toasts with a fixed id; no inline status lines; only "Kopieren" uses a success toast (clipboard not visible).     |
| Every device and OS                               | Pass. Same page on desktop and Android; scrubbing knows Windows paths; tested on Linux with Windows path fixtures.                      |
| Tests in separate files, imports at the top       | Pass. `*_tests.rs` beside the modules; interface logic in `scripts/check-*.ts`.                                                         |
| 500 LoC per file                                  | Pass by design: the parser is its own file (`sink.rs` is at 402), the backend is split into store, merge, commands, notify.             |
| One implementation per rule                       | Pass. Scrub and ticket shared with spec 111; clearing through spec 112; log format parsed against `format_record` in a round-trip test. |
| graphify-first                                    | Pass. The reuse match below started from graphify queries.                                                                              |

Re-check after Phase 1: unchanged, no violation.

## Reuse

### Reused as it is

- **Every toast, created or updated, without touching a call site**: `useVueSonner()` of `vue-sonner`
  (`node_modules/vue-sonner/lib/index.js:357`, public export). It subscribes to the one toast state and yields each new
  toast and each update of an existing id (progress → success/error), including bare `toast(...)` calls (10 sites, e.g.
  `src/composables/useExtensionHost.ts:162`, `src/composables/useChatNotifications.ts:48`).
- **The shape of the session token for the interface**: `src/plugins/diagnosticLog.client.ts:12` / `createLogState` in
  `src/lib/diagnosticLog.ts` hand the log's token to the interface and drop writes of an earlier vault. The toast recorder
  works the same way but with its own token (`message_history::session`), because the log's session id is null when the
  log cannot be attached, which must not stop the toasts (FR-002, FR-014).
- **Cutting a long text at the 098 limit**: `MAX_TEXT` and `messageText` (`src/lib/diagnosticLog.ts:8`, `:63`).
- **Reading the log files in order**: `rotation::files_oldest_first` (`src-tauri/src/diagnostic_log/rotation.rs:18`),
  `SINK.flush_sync` (`src-tauri/src/diagnostic_log/sink.rs:253`), `log_folder` and `active_database` in
  `src-tauri/src/diagnostic_log/commands.rs`.
- **App version for a ticket**: `marketplace::app_version()` (`src-tauri/src/marketplace/mod.rs:156`).
- **Device name to remove from a ticket**: `hardware::hostname::suggested_alias()` (`src-tauri/src/hardware/hostname.rs:27`),
  which already prefers the platform's device name on Android.
- **Opening the ticket form**: `openUrl` of `@tauri-apps/plugin-opener`, as in `src/components/settings/LicensesView.vue:87`.
- **Copying**: `useClipboard({ legacy: true })` of `@vueuse/core`, as in
  `src/components/settings/storage/CredentialsFields.vue:22`.
- **Migration shape and registration**: `src-tauri/src/identity/migrations_diagnostic_log.rs` and
  `haex_migration_source`.

### Extended

- **`extensions::logs::read`** (`src-tauri/src/extensions/logs.rs:78`): gains a read across all extensions of this
  device within a time window (extension id optional, `since`/`until`), and `LogEntry` gains the extension id. Callers
  touched: the settings' extension log view (`src/components/settings/extensions/ExtensionLogsView.vue`) and the bridge's
  `read_own` (`logs.rs:169`); both keep their per-extension query.
- **`local_data` registry** (`src-tauri/src/local_data/registry.rs:30`, `:61`): a new kind `message-history` (Vault,
  Clearable, with the loss text) and the line for the new table; its test over a migrated vault
  (`identity/migrations_local_data_tests.rs`) demands it. Caller touched: spec 112's page lists the new kind.
- **`local_data::clear`** (`src-tauri/src/local_data/clear.rs`, spec 112 US2, T023/T024 open): "Verlauf leeren" calls it
  for the kinds `message-history` and `diagnostic-log`. Not built here; US5 waits for spec 112 US2. Clearing the
  `diagnostic-log` folder while the sink is attached needs the sink to reopen its file: that belongs to spec 112's files
  path.
- **`DiagnosticSink`** (`src-tauri/src/diagnostic_log/sink.rs:72`): gains a throttled "lines were appended" hook, next to
  `on_unwritable`/`on_writable` (`sink.rs:95`, `:101`), so an open page adds new lines without polling. No caller changes.
- **Settings registry** (`src/lib/settings/registry.ts:126`): a new location "Meldungen" (`general.messages`) in `general`, after
  `general.basic`, whose "Protokoll" section (`settings.diagnosticLog`, spec 098) it sits next to.

### New

- **Toast recorder**: `src/plugins/messageHistory.client.ts` (wiring) and `src/lib/messageHistory.ts` (pure: toast →
  record, kind mapping, one entry per toast id with first and last time, repeat count). Looked at: the 098 plugin
  `src/plugins/diagnosticLog.client.ts`, which only sees `console` calls and writes to the plain file; a toast text may
  hold vault content (098 FR-009 forbids it there), so it is a separate recorder writing into the vault.
- **Table `haex_message_history_no_sync`**: `src-tauri/src/identity/migrations_message_history.rs`. Looked at:
  `extension_logs_no_sync` (same shape, but owned per extension with its own cap and purged with the extension) and the
  098 files (no vault content allowed). Neither fits.
- **Message history backend** (record, list, neighbours, reach, prune by 30 days / 500 after a write, at the unlock and hourly, the throttled event):
  `src-tauri/src/message_history/` (`mod.rs`, `store.rs`, `merge.rs`, `commands.rs`, `session.rs`, `notify.rs`). No existing store
  holds toasts.
- **Log line parser and window read**: `src-tauri/src/diagnostic_log/lines.rs`, the inverse of `format_record`
  (`sink.rs:355`) with a round-trip test against it. `snapshot_log` (`commands.rs:169`) only copies bytes; `sink.rs` is at
  402 lines, so the parser goes into its own file.
- **Removal of personal details** (home folder and user name in paths, host/device name, network addresses), shared with
  spec 111 FR-021: `src-tauri/src/report/scrub.rs`. Looked at: `agent_browser/redaction.rs` (removes values the session
  itself filled, known in advance; this removes patterns of the device) and `patch.rs` (debug formatting only).
- **Ticket draft and public ticket link**, shared with spec 111 FR-021: `src-tauri/src/report/ticket.rs`. Nothing exists;
  spec 111 is unbuilt.
- **The page**: `src/components/settings/MessageHistoryView.vue` and its parts; building blocks per the
  `## UI Building Blocks` list.

## UI Building Blocks

### Reused as it is

- **Page frame and list surface**: `SettingsGroup` (`src/components/settings/Group.vue`) and `SettingsRow`
  (`src/components/settings/Row.vue`), the boxed COSMIC/GNOME list every settings page uses.
- **Kind and source filters**: `SettingsMultiSelect` (`src/components/settings/MultiSelect.vue`) for the kinds (empty =
  "Alle"), a second `SettingsMultiSelect` for the source (toasts, log lines, extension logs; empty = "Alle").
- **Text search**: `UiInput` with `prepend-icon` `Search`, as in `src/components/chat/ThreadSidebar.vue:182`.
- **Entry detail and ticket preview**: `ShadcnSheet*` (`haex-ui/components/shadcn/sheet/`): full text, neighbouring
  entries, then the ticket preview with its choices (a flow, which DESIGN.md gives to the sheet).
- **"Verlauf leeren"**: `ShadcnAlertDialog*` (`haex-ui/components/shadcn/alert-dialog/`), with the scope (kept toasts and
  the diagnostic log on this device; extension logs stay) and permanence said before confirmation; the action is
  `UiButton` with the destructive variant.
- **Actions** ("Ticket öffnen", "Kopieren", "Öffentliches Ticket", "Filter zurücksetzen", "Ältere laden"): `UiButton`
  (`haex-ui/components/ui/button/index.vue`).
- **Link to "Protokoll" (098)**: a `SettingsRow` with `to`, pointing at the location `general.basic`, where the "Protokoll" section (`settings.diagnosticLog`) lives.

### Extended

- None.

### New

- **`SettingsLogEntry`** (`src/components/settings/LogEntry.vue`): one entry of a log list: kind as text (never colour
  alone), time, origin (app area, extension name or backend module), the text with line breaks kept, optional technical
  detail in monospace, and an optional click to open it. Today this markup lives inside a page,
  `src/components/settings/extensions/ExtensionLogsView.vue:86-110`, and the new page needs the same; a building block
  must not live inside a page, so it is drawn out and `ExtensionLogsView` uses it. DESIGN.md §4 gains:
  `| SettingsLogEntry | One entry of a log or message list | Kind (error, warning, success, information), optional origin and detail | Kind shown as text and status colour; opens on click when the list offers details | src/components/settings/LogEntry.vue |`

### Feedback (DESIGN.md §6 and constitution `haex-vault-ui-feedback`)

- **Load error** (history or log cannot be read): error toast with a fixed id, the rest of the list stays (FR-014). The
  toast is itself kept and sends the appended event, so it is shown once when the state turns unreadable, not on every
  refresh.
- **Success**: the list itself shows a cleared history; only "Kopieren" uses a success toast, because the clipboard is
  not visible.
- **Empty**: a short line, with "Filter zurücksetzen" when filters hide everything (US3 scenario 5).
- **Loading**: the shared loading state while the first page of entries is read.
- **Destructive**: the alert dialog above.
- **Keyboard and focus**: entries are reachable and open with Enter; icon-only actions carry an accessible label.

## Project Structure

### Documentation (this feature)

```text
specs/117-message-history/
├── plan.md              # this file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── commands.md
│   └── events.md
├── checklists/requirements.md
└── tasks.md             # Phase 2 (/speckit-tasks)
```

### Source Code (repository root)

```text
src-tauri/src/
├── message_history/
│   ├── mod.rs               # module docs, registration of commands
│   ├── store.rs             # table access: upsert, prune, list toasts in a window   (+ store_tests.rs)
│   ├── merge.rs             # one list from toasts, log lines, extension entries     (+ merge_tests.rs)
│   ├── commands.rs          # session, record, list, around, ticket, reach           (+ commands_tests.rs)
│   ├── session.rs           # the vault session token, made at the unlock, cleared at the close
│   └── notify.rs            # the throttled appended event                           (+ notify_tests.rs)
├── report/
│   ├── mod.rs
│   ├── scrub.rs             # personal details out (shared with spec 111)            (+ scrub_tests.rs)
│   └── ticket.rs            # draft, environment, issue link (shared with spec 111)  (+ ticket_tests.rs)
├── diagnostic_log/
│   ├── lines.rs             # NEW: parser of the log files                           (+ lines_tests.rs)
│   └── sink.rs              # EXTENDED: appended hook
├── extensions/logs.rs       # EXTENDED: read across extensions, extensionId; write notifies
├── identity/migrations_message_history.rs   # NEW migration                          (+ _tests.rs)
└── local_data/registry.rs   # EXTENDED: kind message-history

src/
├── lib/messageHistory.ts                    # NEW pure recorder logic                (+ scripts/check-message-history.ts)
├── plugins/messageHistory.client.ts         # NEW recorder wiring
├── lib/settings/registry.ts                 # EXTENDED: location "Meldungen"
├── components/settings/LogEntry.vue         # NEW shared building block
├── components/settings/extensions/ExtensionLogsView.vue  # uses LogEntry
├── components/settings/MessageHistoryView.vue            # NEW page
├── components/settings/MessageHistoryFilters.vue         # NEW part of the page
├── components/settings/MessageHistorySheet.vue           # NEW entry detail + ticket preview
└── i18n/locales/{de,en}.json                # texts

scripts/e2e/scenarios/message-history.test.ts             # NEW e2e (M1, M2)
DESIGN.md                                                 # one component line
```

**Structure Decision**: the existing Tauri + Nuxt layout. The backend gets one module per concern (`message_history`,
`report`) so that spec 111 reuses `report` without pulling in the history; the page is split into view, filters and
sheet to stay under 500 lines each.

## Delivery order

1. Shared parts first: `diagnostic_log/lines.rs`, the `extensions::logs` extension with its callers, `LogEntry.vue` with
   `ExtensionLogsView` moved onto it and the DESIGN.md line.
2. US1: migration, registry line, store, record command, recorder plugin, page with the toast list.
3. US2: merge with log lines and extension entries, neighbours, appended event.
4. US3: filters and search.
5. US4: `report` (scrub, ticket), sheet with preview, copy and link.
6. US5: after spec 112 US2 is merged: "Verlauf leeren" through spec 112's deletion.

## Complexity Tracking

No constitution violation.
