# Tasks: Limits of an extension's backend per device

**Input**: `specs/129-backend-limits/` (plan.md, spec.md, research.md, data-model.md, contracts/, quickstart.md)

**Tests**: written first and seen to fail (plan, Testing). Rust tests live in `*_tests.rs` next to the module.

**Header for every task**: work in a linked worktree (the commit hook refuses the primary checkout). Before writing a new
named function, struct or module, ask the graph (`graphify query "<intent>"`). Cargo runs inside `nix develop` from
`src-tauri/`; on a machine with 32 GiB build the tests with `--no-default-features -j1` and
`--config profile.dev.package.haex.debug=0`. A source file has at most 500 lines. Generated files under
`src/types/bindings/` that only change formatting are not committed. Paths below are repository-relative.

## Format: `[ID] [P?] [Story] Description`

## Phase 1: Setup

No setup: no new dependency, module tree or tool.

## Phase 2: Foundational (blocks every story)

- [ ] T001 Test `src-tauri/src/identity/migrations_backend_limits_tests.rs`: after the `backend_limits` migration the table
      `extension_backend_limits` exists with the columns and keys of data-model.md, is in the synced tables, a row for a
      missing extension or device is refused, deleting the extension or the device deletes its rows, and a row with the nil
      device can be written
- [ ] T002 Add `src-tauri/src/identity/migrations_backend_limits.rs` with migration `NNNN_backend_limits` (the next number
      free on `origin/main`), register it in `src-tauri/src/identity/migrations.rs`, add the table to
      `SYNCED_TABLES` where `extension_limits` is listed, and raise `HAEX_TRIGGER_VERSION` with a history line in
      `src-tauri/src/identity/trigger_version.rs`
- [ ] T003 Test `src-tauri/src/extensions/backend/effective_tests.rs`: the ceiling for the totals of research R2 and for 0;
      the order own, confirmed request, default for each value; a request below the default is kept; memory above the ceiling
      is capped; a run time of 0, below 1000 or above 3600000, and a memory below 16 MiB for an own value, give the default;
      fuel is the run time in seconds times 1e9
- [ ] T004 Change `src-tauri/src/extensions/backend/limits.rs`: `DEFAULT.wall_clock` 60 s, add `FUEL_PER_SECOND = 1e9` with
      `DEFAULT.fuel` derived from it, update the header comment; adjust the tests under `src-tauri/src/extensions/backend/` that
      assume 10 s or a fuel of 1e10 so that they pass their own short bounds
- [ ] T025 [P] In `src-tauri/src/hardware/mod.rs` draw `total_ram_bytes()` out of `probe()` and let `probe()` call it
- [ ] T005 Add `src-tauri/src/extensions/backend/effective.rs`: the ranges (run time 1000 to 3600000 ms, memory from 16 MiB),
      `memory_ceiling(total_ram_bytes)` as in research R2, and a pure
      `resolve_bounds(own, confirmed, total_ram_bytes) -> RunBounds`; register it in `backend/mod.rs`
- [ ] T006 Test `src-tauri/src/extensions/registry/backend_limits_tests.rs`: read of the confirmed request (nil device) and
      of this device's row; set writes only the given fields; a value out of range is refused naming the field and writes
      nothing; reset of one field and of both; two devices of one vault keep different own values; an extension that is not
      installed is refused
- [ ] T007 Add `src-tauri/src/extensions/registry/backend_limits.rs`, modelled on `registry/limits.rs`: `confirmed(q, ext)`,
      `own(q, ext, device)`, `confirm_request(tx, ext, request)` (an empty request deletes the row), `set`, `reset`; a row that cannot be read counts as not set.
      Delete the extension's rows in the statement list of `registry/remove.rs`, next to `extension_limits`, with data kept as
      well (removing only marks the `extensions` row, so no cascade fires), with a test in `registry/remove_tests.rs`

**Checkpoint**: the values can be stored and resolved; no call uses them yet.

## Phase 3: User Story 1 - the request takes effect and is confirmed (P1) 🎯 MVP

**Independent test**: install a bundle that asks for 120 s and 256 MiB, run a call that needs both.

- [ ] T008 [US1] Tests in `src-tauri/src/extensions/backend/invoke_tests.rs` or a new `effective_call_tests.rs`: with a
      confirmed request a call gets memory above 64 MiB (`grow`) and, with short test values, the confirmed run time
      (`forever`); a development frame gets its manifest's request
- [ ] T009 [US1] In `src-tauri/src/extensions/backend/mod.rs` `call`: resolve the bounds once at the start of the call from
      `registry/backend_limits.rs` and `hardware::total_ram_bytes()` (kept in a `OnceLock`), for a development frame from
      the request of `dev_source::declared`; pass them to `call_with`. Calls that run keep their bounds
- [ ] T010 [P] [US1] Test `src-tauri/src/extensions/backend/install_check_tests.rs`: a request below 1000 or above 3600000 ms
      is refused with `backend_resources_out_of_range` naming the key; the bounds themselves are accepted
- [ ] T011 [US1] Add `BundleRejection::backend_resources_out_of_range` in `src-tauri/src/extensions/bundle/mod.rs`, check the
      run time in `src-tauri/src/extensions/backend/install_check.rs`, and add the text for the new rejection kind wherever the
      two existing backend kinds are translated in `src/`
- [ ] T012 [US1] Tests in `src-tauri/src/extensions/registry/install_backend_tests.rs`: a first install stores the request as
      confirmed; an update that raises either value is refused with `backend_resources_not_confirmed` without `confirmed` and
      stores the new request with it; an update that asks the same or less passes and stores it; no request stores no row;
      an update that drops the request deletes the stored row without a question; each value is compared with the confirmed
      value of that field, with the default only where none was confirmed (with 5 s confirmed, an update asking 30 s raises);
      an equal or lower value does not raise
- [ ] T013 [US1] In `src-tauri/src/extensions/registry/install.rs` and `install_preview.rs`: the `raises` rule of research R5,
      the refusal in `install`, the write or deletion of the confirmed request in the registry write, and `InstallPreview.backend`
      (contracts/install-preview.md) filled by `preview_of`, by `dev::preview` and empty in `InstallPreview::refused`;
      regenerate the bindings
- [ ] T014 [US1] Add `src/components/extensions/BackendResources.vue` (seconds and MiB, a marker above the default), show it
      in `src/components/extensions/InstallDialog.vue`, add `preview.backend.raises` to `needsConfirmation` with its own
      checkbox text, add the keys to `src/i18n/locales/de.json` and `en.json`, and add the component's line to `DESIGN.md` §4

**Checkpoint**: an extension that asks for more gets it after the user confirmed it.

## Phase 4: User Story 2 - a device protects itself (P1)

**Independent test**: the same bundle on two totals of memory gives different effective memory.

- [ ] T015 [US2] Tests in `install_backend_tests.rs` and `effective_tests.rs`: the preview says `throttled` and the effective
      memory for a request above the ceiling of a given total; a call is run with the ceiling, not refused
- [ ] T016 [US2] Let `preview_of` compute `effective` and `throttled` from `resolve_bounds`, and show the note "this device
      gives less" with the value in `src/components/extensions/BackendResources.vue` (keys in both locales)

## Phase 5: User Story 3 - the user changes the limits on a device (P2)

**Independent test**: change a value in the settings, make a call, see the new limit; the other device is unchanged.

- [ ] T017 [US3] Tests `src-tauri/src/extensions/commands/backend_limits_tests.rs`: the view of
      contracts/backend-limits-commands.md, `hasBackend: false`, a refused value, set then call gets the new run time, the
      value stays through an update, and the three commands are not on the bridge allowlist
- [ ] T018 [US3] Add `src-tauri/src/extensions/commands/backend_limits.rs` with `extension_backend_limits_get`, `_set`,
      `_reset`, register them in `src-tauri/src/invoke_handler.rs` and wherever `extension_limits_set` is listed (see
      `commands/permissions_tests.rs`); regenerate the bindings
- [ ] T019 [US3] Draw the commit-on-blur row of `src/components/settings/extensions/ExtensionLimitsView.vue` into
      `ExtensionLimitRow.vue` with an optional reset action; `ExtensionLimitsView.vue` uses it and looks and behaves as before
- [ ] T020 [US3] Add `src/components/settings/extensions/ExtensionBackendLimitsView.vue` with `ExtensionLimitRow` (run time in
      seconds, memory in MiB, range, the note when the device gives less, reset), show it in `ExtensionDetailView.vue` for an
      installed extension with a backend, add the keys to both locales

## Phase 6: Polish

- [ ] T021 In `src-tauri/src/extensions/backend/mod.rs` `call_with` and `log_failure`: the log entry of `timeout`,
      `out_of_memory` and `out_of_cpu` carries `limit` and `value` of the bounds used (FR-018); test in `log_tests.rs`
- [ ] T022 [P] Test that no bridge method changes a limit (SC-004): run the backend allowlist through the bypass corpus of
      `host_call_tests.rs` and assert the rows of `extension_backend_limits` are unchanged
- [ ] T023 [P] Update `specs/110-wasm-extension-backend/contracts/manifest-backend.md` (the request now has an effect, the
      range) and `docs/plans/2026-12-04-wasm-backend-design.md` "Resources" (what spec 129 built and what it dropped)
- [ ] T024 Run the backend and registry tests, clippy with `--all-targets -- -D warnings`, `cargo fmt --check`, the frontend
      lint and type check, and `python3 .code-checks/check.py`; walk quickstart.md steps 2 to 5 in the app

## Dependencies

Phase 2 before all. US1 before US2 (the preview view) and before US3 (the row of this device and the calls that read it).
T019 before T020. T021 to T023 after US1.

## Parallel work

T010 next to T008 and T009. T022 and T023 next to each other. Frontend T014 can start once T013's bindings exist.

## Delivery

One PR per phase group keeps reviews small: Phases 2 and 3 (MVP), then 4 and 5, then 6.
