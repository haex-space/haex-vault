# Implementation Plan: Manage the data that stays on a device

**Branch**: `docs/112-plan` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/112-device-local-data/spec.md`

## Summary

One registry in the backend says which data stays on the device and what each part is: every table that stays (the
`_no_sync` suffix of ADR 0001) and every folder belongs to exactly one **kind** with a class (clearable, at own risk or
protected), a
scope (this vault, or shared by all vaults of the device) and a reason. A page of the settings lists the kinds with their
sizes and deletes a clearable kind after a confirmation. The deletion removes the rows in one transaction, then writes the
file clean (`secure_delete` is already on, then `VACUUM` and a truncating WAL checkpoint); folders are renamed first and
removed after, so a kind is deleted or whole. A test over a fully migrated vault fails when a table has no kind, which is
the guarantee of FR-007. The default of the registry is **protected**: a kind is clearable only when someone wrote down what
the person loses. The one exception is an extension's data (research R6): what its signed manifest declares safe is
clearable, the rest is "at own risk", deletable one extension at a time after a warning the person acknowledges. The
reasoning is in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (rust-version 1.95) in `src-tauri`; TypeScript and Vue 3 (Nuxt) for the page.

**Primary Dependencies**: Existing only: `haex-crdt` (`Database::with_connection`, the raw connection), `rusqlite` (through
it), `tauri`, `ts-rs` (bindings in `src/types/bindings`). SQLite's `dbstat` is already used by
`extensions/registry/list.rs`. No new crate.

**Storage**: The vault database (the `_no_sync` tables, one new table is not needed) and the folders under
`<AppLocalData>/vaults/<name>/` (the vault's own: `logs/`), `<AppLocalData>/models/` (shared) and `<AppCache>/`
(shared: thumbnails, pasted attachments, notification icons, scratch). Nothing new is stored.

**Testing**: `cargo test` with tests in separate `*_tests.rs` files next to their module; a classification test over a
migrated vault (the migration runner of `identity/`); `node --test` for the page's pure logic (as `scripts/check-*.ts`); one e2e scenario in
`scripts/e2e/scenarios/` (delete a kind, check sizes and that the app works).

**Target Platform**: Linux, macOS, Windows, Android. The folders resolve through Tauri's path API on all four.

**Project Type**: Desktop and mobile app (Tauri): backend module plus one settings page.

**Performance Goals**: The page lists in under 1 s on a vault of 1 GB (sizes from `dbstat`; folder sizes by a walk in a
blocking task, off the UI path). A deletion of a kind of 100 MB ends in under 10 s on a desktop; `VACUUM` dominates and
is the only step that grows with the vault.

**Constraints**: A deletion never leaves a kind half deleted (FR-005, SC-006). `VACUUM` needs up to the file's size in
free space (research R4). The commands are guardrails: no agent calls them (ADR 0006, as `diagnostic_log`).

**Scale/Scope**: About 45 device-local tables (research R1), three shared folders, one folder per vault, one kind per
installed extension, or two when its manifest declares part of its data safe to delete. A new table is one line in the
registry.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

The constitution (`.specify/memory/constitution.md`) holds hard invariants about secrets in git, paths in versioned
config, pinned references and review gates. This feature touches none of them: it commits no secret and no path, and the
registry holds table names and folder names relative to Tauri's directories, never a machine path. The classification
check is the kind of guarantee the Development Workflow asks for (a decision that holds as the project grows).
**Pass**, before and after the design.

## Project Structure

### Documentation (this feature)

```text
specs/112-device-local-data/
├── plan.md              # This file
├── research.md          # Phase 0: the decisions and what they rest on
├── data-model.md        # Phase 1: kinds, classes, the first classification
├── quickstart.md        # Phase 1: how to see it work
├── contracts/
│   └── local-data-commands.md   # Phase 1: commands, actions, events
└── tasks.md             # Phase 2 ($speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src-tauri/src/local_data/
├── mod.rs            # Kind, Class, Scope, the commands' entry points
├── registry.rs       # the table of kinds: one line per table, one per folder
├── folders.rs        # LocalFolder: every folder the app keeps, resolved in one place
├── scan.rs           # sizes: dbstat for tables, a walk for folders, the "other" remainder
├── clear.rs          # the deletion: transaction, rename-then-remove, VACUUM, the report
├── commands.rs       # local_data_list, local_data_clear, local_data_clear_all
├── registry_tests.rs # every table of a migrated vault has a kind; protected refuse
├── scan_tests.rs
├── clear_tests.rs
└── commands_tests.rs
src-tauri/src/identity/migrations_*.rs   # unchanged
src/components/settings/LocalDataView.vue          # the page
src/components/settings/LocalDataKindRow.vue       # one kind: size, class, reason, delete
src/lib/localData.ts                               # grouping, totals, the confirmation text
src/lib/actions/settingsActions.ts                 # settings.localData.clear (guardrail)
src/types/bindings/LocalDataKind.ts …              # generated by ts-rs
scripts/e2e/scenarios/local-data-clear.test.ts
```

**Structure Decision**: One new backend module, `local_data`, that owns the registry and the deletion and knows nothing
of what a kind means; the owners of the data (diagnostic log, extensions, models, sync rules) keep their own code and
expose one small function where deleting needs their cooperation (the log sink truncates its own file; the extension
host unloads development versions). The page is one settings page beside the other settings pages.

## Complexity Tracking

No constitution violations to justify. One deliberate cost: the registry is a hand-kept table, so a person adding a
table touches one more file. That cost is the point of FR-007, and the test names the table and the line to add.
