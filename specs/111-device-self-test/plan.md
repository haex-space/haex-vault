# Implementation Plan: Device self-test

**Branch**: `docs/111-plan` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/111-device-self-test/spec.md`

## Summary

A developer page, a settings category that shows only while developer mode is on, starts a run of suites inside the running
vault. Which vault may run it is decided before anything is read: the published test vault (recognised by its identity and
the fingerprint of its entries) or a vault the person declared (a row in a table that does not sync). The suites that ship
with the app run in the backend (the platform probe's steps move there; the steps that need the app's web view run in the
window and report back over IPC). Checks that need a real extension frame come from a test extension that the app calls
as a tool of the extension (direction A of ADR 0004), and that keeps its results in its own `_no_sync` tables, which the
app reads by a published contract. Every step goes to the diagnostic log (spec 098) under a run id; the report is built
from typed fields, never from vault content, and holds the log lines of the run. A run writes only to `_no_sync` tables
and device files, and a test compares a digest of what the sync would send before and after. A report is shared by the
person's choice: a public ticket form with a scrubbed summary, or an encrypted upload to a mailbox on the project's server.
A script merges the reports of several devices. Results are deleted through the registry of spec 112. The reasoning is in
[research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (rust-version 1.95) in `src-tauri`; TypeScript and Vue 3 (Nuxt) for the page; a
TypeScript script for merging reports; a signed WebExtension-style bundle (`.xt`) for the test extension.

**Primary Dependencies**: Existing only: `haex-crdt` (raw connection), `tauri`, `tauri-plugin-opener` (the ticket form),
`reqwest` (the mailbox), `sysinfo` and `hardware/` (environment), `flate2` (compress before encrypting),
`chacha20poly1305` and `nostr` with `nip44` (the sealed report, research R12), `sha2`, `ts-rs`. No new crate.

**Storage**: Three tables that do not sync (`selftest_state_no_sync`, `selftest_runs_no_sync`,
`selftest_results_no_sync`), the test extension's own `_no_sync` table, and saved reports as files in the vault's folder.
Nothing new in any synced table.

**Testing**: `cargo test` with tests in `*_tests.rs` files next to the module; `node --test` for the merge script and the
page's pure logic; the existing e2e harness for a run of the app's own suites on Linux and the Android emulator; the
real-device runs are the product of this feature, so Windows, macOS and the phone run the suite itself.

**Target Platform**: Linux, macOS, Windows, Android.

**Project Type**: Desktop and mobile app (Tauri): a backend module, a settings category, an extension bundle, a script and a
build script for the published vault. The mailbox is another repository.

**Performance Goals**: A full run on a reference device ends in 15 minutes (SC-001); the page shows each result within a
second of its arrival.

**Constraints**: A run writes nothing that syncs (FR-008, SC-009, SC-010); a report holds no content of the vault (SC-011);
nothing leaves the device without the person's choice (FR-020); one run at a time (FR-019); every check has a deadline.

**Scale/Scope**: Four first suites (platform, files, media server and encryption vectors, memory) plus the extension's file
streams; about 40 checks; a report of some hundred KiB with log lines.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

- **I. No secrets in git**: The published test vault has a well-known passphrase on purpose, and the vault file is an
  encrypted blob. Neither may be committed as such. Decision: the file is **never committed**; it is built by a script and
  by CI and published as a release asset, and the passphrase (which protects nothing, by design) is documented as a public
  test value in an ADR that follows ADR 0012 (public test signing keys). The ADR is a task of the first stage. The project's public key
  for the mailbox is a public key, not key material.
- **II, III, IV**: No local paths and no cross-repository reference without a pinned revision. The mailbox contract names its
  repository and a pinned revision when the server side exists.
- **V, VI**: No new allowlist entry, no change of instructions.
- **VII**: A missing mailbox never blocks local work: a run, the report and the saved file need no network.
- **VIII**: No output tells anyone to conceal anything.

**Pass**, with the ADR of the first stage as the condition. Re-checked after the design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/111-device-self-test/
├── plan.md              # This file
├── research.md          # Phase 0: decisions and what they rest on
├── data-model.md        # Phase 1: tables, run, check, report
├── quickstart.md        # Phase 1: how to see it work
├── contracts/
│   ├── commands.md              # backend commands and events of the page
│   ├── report-schema.md         # the report file, version 1
│   ├── test-extension.md        # what an extension delivers, and how the app asks
│   └── mailbox.md               # what the app sends, what the server must do
└── tasks.md             # Phase 2 ($speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src-tauri/src/selftest/
├── mod.rs                # SelfTest state, one-run guard, events
├── eligibility.rs        # published / declared / refused, before any read
├── published.rs          # identity and content fingerprint, the refusals of sync, link, share
├── declaration.rs        # declare, undeclare, reference-device mark
├── runner.rs             # runs suites, dependencies, deadlines, outcomes, stop on dev mode off
├── suite.rs              # Check, Outcome, Suite trait, the registry of suites
├── suites/{platform,files,media,vectors,memory}.rs   # the app's own suites
├── window_checks.rs      # asks the window to run its checks, takes the steps back
├── extension_suite.rs    # calls the test extension, reads and validates its rows
├── store.rs              # runs and results in the _no_sync tables
├── report.rs             # the report: typed fields, environment, log lines, text rendering
├── scrub.rs              # personal details out of what is shared publicly
├── submit.rs             # public ticket URL; private upload (seal, send, receipt)
├── sync_digest.rs        # what the sync would send, before and after
├── cleanup.rs            # files of a run, interrupted runs, level restore at start
├── commands.rs
└── *_tests.rs
src-tauri/src/identity/migrations_selftest.rs     # the three tables (next free number)
src-tauri/src/platform_probe.rs                   # keeps CI; its steps call selftest::suites::platform
src-tauri/examples/build_test_vault.rs            # builds the published vault from a public seed
src/components/settings/developer/                # the category: SelfTestView, RunView, ReportView, SubmitView
src/lib/settings/registry.ts                      # category `developer`, shown while developer mode is on
src/lib/selftest.ts                               # pure: grouping, summary, the confirmation texts
extensions/selftest/                              # the test extension's sources (manifest, frame page, checks)
scripts/merge-selftest-reports.ts                 # the merge of several devices
docs/adr/0030-public-test-vault-passphrase.md     # follows ADR 0012
scripts/e2e/scenarios/selftest-*.test.ts
```

**Structure Decision**: One backend module that owns the run, the gate and the report, and that depends on the owners of
what it checks only through small functions they already have (the probe's steps, the media server, the vectors). The test
extension is a separate bundle in this repository so its checks and the app's contract change together. The page is a new
settings category beside the other categories.

## Complexity Tracking

| Choice                                             | Why it is needed                                                     | Simpler option and why not                                                                       |
| -------------------------------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| A test extension bundle in the repository          | Checks from inside a real frame cannot run from the backend          | Run them from the app's window: the window is not an opaque-origin extension frame (spec 109 R5) |
| A hybrid seal for the private report               | NIP-44 takes at most 65 535 bytes, a report with log lines is larger | Only NIP-44: needs chunking; new crypto code is the alternative and worse                        |
| A published vault built by a script, not committed | Principle I: no encrypted blob and no password in git                | Commit the file: violates the principle                                                          |
