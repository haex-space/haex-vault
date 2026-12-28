# Implementation Plan: Limits of an extension's backend per device

**Branch**: `docs/129-backend-limits` | **Date**: 2026-12-28 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/129-backend-limits/spec.md`

## Summary

A backend's limits stop being constants. One function resolves them when a call starts: the user's own value on this device,
else the request the user confirmed, else the default, with memory capped by a ceiling computed from the device's total
memory. The request comes from the manifest's `backend.resources`, which spec 110 already parses and ignores. It is shown in
the install dialog and confirmed there. An update that raises it asks again. The user changes and resets the two values
(run time, memory) per device in the extension's settings. Computation (fuel) follows the run time and is not shown.

## Technical Context

**Language/Version**: Rust (Tauri backend, `src-tauri/`), TypeScript and Vue 3 (Nuxt) for the dialog and settings

**Primary Dependencies**: existing only: `wasmtime` (spec 110), `sysinfo` through `hardware::total_ram_bytes`, `haex-crdt`, `ts-rs`

**Storage**: one new CRDT-synced table `extension_backend_limits` (a new migration), keyed by extension and device (ADR-0001)

**Testing**: `cargo test` next to the modules (`*_tests.rs`, tests first and seen to fail), the fixtures of spec 110
(`forever`, `grow`, `echo`) for limits that really stop a component

**Target Platform**: desktop and Android (the same code; the ceiling reads the device's memory on both)

**Project Type**: desktop and mobile app

**Performance Goals**: resolving the limits adds one indexed read to a call that already reads the registry; no measurable
change to the 5 ms budget of spec 110

**Constraints**: a stored value that cannot be read never means "no limit" (FR-009); no limit may be changed from the
extension's page or backend (FR-017); the vault stays under the memory of the ceiling formula (SC-002)

**Scale/Scope**: two values per extension and device; at most a few hundred rows

## Constitution Check

Checked against `.specify/memory/constitution.md` 1.4.0. No secrets, no local paths and no cross-repository references are
introduced (I, II, IV). Nothing here reads a relay (VII). No instructions to agents change (VI). **Pass**, no violations.

Re-checked after the design: the new table follows ADR-0001, the one sentinel row convention it names is the only one used.
**Pass.**

## Reuse

Produced by `speckit.reuse.plan` on 2026-12-28 from the code at `origin/main` (`97f79d3e3`).

### Reused as it is

- `QueueBounds::DEFAULT.running_device` (`backend/limits.rs`): the four in the ceiling formula.
- `registry::install::apply_declarations`, `ExistingInstall`, the `confirmed` flag of `install` and of
  `ExtensionInstallArgs` (`registry/install.rs:61,400`): the one "the user confirmed the warnings shown" path.
- `dev_source::declared` (`backend/dev_source.rs`, issue #1621): the request of a development version.
- `BackendResources` (`bundle/manifest.rs:82`): the parsed request, already there.
- `known_devices` sentinel row of ADR-0001 for the vault-wide confirmed request.
- Settings and dialog building blocks (see UI Building Blocks).

### Extended

- `hardware` (`src-tauri/src/hardware/mod.rs:81`): the memory read of `probe()` becomes `total_ram_bytes()`, which `probe()`
  calls too. A backend call uses only this one, because `probe()` also runs `nvidia-smi` on CUDA builds (up to 500 ms).
  Callers of `probe()` are unchanged.
- `RunBounds` (`backend/limits.rs`): `DEFAULT.wall_clock` 10 s to 60 s; `fuel` becomes a function of the wall clock
  (`FUEL_PER_SECOND`). Callers: `backend/mod.rs::call` (the only non-test caller;
  `host_call.rs:40` is the test bridge and keeps `DEFAULT`). The tests that name `DEFAULT.wall_clock` or `.fuel` change with it.
- `backend/install_check::check` (`install_check.rs`): refuses a request outside 1 s to 1 h with a new
  `BundleRejection::backend_resources_out_of_range` next to the two it has (`bundle/mod.rs:41`). Callers: install,
  `extension_install` before the drain. A development version is not refused: `effective.rs` treats an out-of-range
  request as not set.
- `InstallPreview` (`registry/install.rs:74`): a `backend` view (request, effective on this device,
  whether it raises the confirmed one). Callers: `preview_of`, `dev::preview`, `InstallPreview::refused`, the generated
  `src/types/bindings/InstallPreview.ts`.
- `registry::install::install` (`registry/install.rs:400`): refuses with `backend_resources_not_confirmed` when the request
  raises the confirmed one and `confirmed` is false; writes the confirmed request in the same write as the registry rows.
- `backend::log_failure` and `call_with` (`backend/mod.rs`): the log entry of a call that ended on a limit names the limit
  and its effective value (FR-018).
- `ExtensionLimitsView.vue` (`src/components/settings/extensions/`): its commit-on-blur row (draft, whole-number check,
  stored value comes back, range text) is drawn out into a shared row component, so the new group does not carry a second
  copy. The existing view keeps its behaviour; its only caller is `ExtensionDetailView.vue`.
- `InstallDialog.vue` (458 lines, limit 500): one more `<ExtensionsBackendResources>` and one more term in
  `needsConfirmation`. Nothing else is added to the file.
- `src/i18n/locales/de.json` and `en.json`: new keys under `extensions.install` and `settings.extensions`.

### New

- `backend/effective.rs` (`resolve_bounds(q, extension, device, request, total_ram) -> RunBounds`, the memory ceiling, the
  ranges): nothing resolves limits today. Candidates looked at: `sql::exec::limits_of` (reads the vault-wide
  `extension_limits` row of the SQL limits; a different table and unit, and extending it would put the device and the ceiling
  into the SQL path); `RunBounds` itself (a plain struct on purpose, `limits.rs` header). Lives in its own file because
  `backend/mod.rs` has 182 lines and `limits.rs` is the constants.
- `registry/backend_limits.rs` (`get`, `set`, `reset`, `confirm_request` over the new table), modelled on
  `registry/limits.rs` (191 lines). A second table, so a second file; not folded into `limits.rs`, whose struct and bounds are
  the SQL limits.
- `commands/backend_limits.rs`: `extension_backend_limits_get`, `_set`, `_reset`, registered in `invoke_handler.rs`.
- `identity/migrations_backend_limits.rs` and its test file: migration `NNNN_backend_limits` (next free number), the table, the entry in
  `SYNCED_TABLES`, a bump of `HAEX_TRIGGER_VERSION`.
- `src/components/extensions/BackendResources.vue` and `src/components/settings/extensions/ExtensionBackendLimitsView.vue`.

## UI Building Blocks

Produced by `speckit.design.plan` against `DESIGN.md` on 2026-12-28.

### Reused as it is

- `UiDrawerModal` (the install dialog's panel), `ShadcnCheckbox` and the `<section>` with an `h2` of the dialog's permission
  group (`InstallDialog.vue`): the install dialog's frame and its confirm checkbox.
- `SettingsGroup`, `SettingsRow`, `SettingsField` (`DESIGN.md` §4): the settings group and its rows.
- `UiInput` (`type="number"`) as in `ExtensionLimitsView.vue`.
- The app toast for a refused value and the stored value coming back (`DESIGN.md` §6).

### Extended

- The commit-on-blur row of `ExtensionLimitsView.vue` becomes `ExtensionLimitRow.vue`, one component for both groups.
  It gains one option, an optional reset action; with none it looks and behaves as now.
- `InstallDialog.vue`: the confirm checkbox (`confirmReplace`) gets a second text for "this update asks for more than you
  confirmed".

### New

- `ExtensionsBackendResources` (`src/components/extensions/BackendResources.vue`): a section of the install dialog that
  shows requested run time and memory in seconds and MiB, a note when this device gives less, and a marker when a value is
  above the default. No existing building block shows a requested value next to its effective one. It lives in the shared
  extension components, not in the dialog, and adds a line to `DESIGN.md` §4.
- The group `ExtensionBackendLimitsView` in settings is built from existing rows and needs no line of its own.

Feedback checked against §6: success shows the new effective value in the field; an error is a toast and keeps the stored
value; loading disables the field as `ExtensionLimitsView` does; the empty case (no backend) hides the group.

## Project Structure

### Documentation (this feature)

```text
specs/129-backend-limits/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── backend-limits-commands.md
│   └── install-preview.md
└── tasks.md            (by /speckit-tasks)
```

### Source Code

```text
src-tauri/src/
├── extensions/
│   ├── backend/{limits.rs, effective.rs, mod.rs, install_check.rs}
│   ├── bundle/mod.rs                      (+ one rejection)
│   ├── registry/{backend_limits.rs, install.rs, install_preview.rs}
│   └── commands/backend_limits.rs
├── identity/{migrations.rs, migrations_backend_limits.rs, trigger_version.rs}
└── invoke_handler.rs
src/
├── components/extensions/{BackendResources.vue, InstallDialog.vue}
├── components/settings/extensions/{ExtensionLimitRow.vue, ExtensionLimitsView.vue, ExtensionBackendLimitsView.vue, ExtensionDetailView.vue}
└── i18n/locales/{de,en}.json
```

**Structure Decision**: Rust changes stay in the extension modules of spec 110 and 017; the frontend changes are the install
dialog and the extension's settings page. No new top-level module.

## Complexity Tracking

No constitution violations. Two choices that look like extra weight and are not: the sentinel row for the confirmed request
(one table instead of a second, vault-wide one) and the shared row component (instead of a copy of the existing one).
