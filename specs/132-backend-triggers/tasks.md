# Tasks: Background runs and agent tools for extension backends

Tests come first and are seen to fail. Rust paths are under `src-tauri/src/`.

## Phase 1: vault-sdk (blocks everything else)

- [ ] T001 In vault-sdk `crates/haex-bundle/src/backend.rs` and `tools.rs`: tests, then `backend.background` and
      `tools[].backend` as optional booleans; a backend tool in a manifest without a `backend` block is refused
      (contracts/manifest-background.md)
- [ ] T002 In vault-sdk: the same two keys in the TypeScript manifest types and the manifest documentation; `sdk.tools.register` refuses a backend tool
- [ ] T003 In haex-vault: pin the merged vault-sdk revision by its full commit id in `src-tauri/Cargo.toml`

## Phase 2: Foundational

- [ ] T004 Test `extensions/bundle/manifest_tests.rs`: both keys are read; absent means false
- [ ] T005 `extensions/bundle/manifest.rs`: `BackendDecl.background`, `ManifestTool.backend`
- [ ] T006 Test `extensions/backend/unattended_tests.rs`: a run reaches the component with its kind; a permission that would
      prompt is refused, no question is registered or emitted, the log names method, resource type, action and target; for each permission kind of the list, a grant without
      "remember" does not count and a denial without "remember" still does; every bridge method outside
      contracts/unattended-methods.md answers "not supported", every name in it exists; closing the vault session cancels
      a running one; disabling the extension cancels it
- [ ] T007 `extensions/bridge/frames.rs`: the `unattended` flag and a constructor that does not register the session
- [ ] T008 `extensions/bridge/dispatch.rs` and `backend_methods.rs`: no question for an unattended session, the list of
      allowed methods
      In `extensions/bridge/context.rs` (or where `CallContext` lives) one accessor for temporary decisions that drops
      grants and keeps denials for an unattended session, used by `bridge/database.rs`, `web_address.rs`, `fs/mod.rs`,
      `mail/mod.rs`, `contacts.rs`, `passwords.rs`, `remote_storage.rs` and `notifications.rs`.
      `extensions/backend/host_call.rs`: for an unattended session, log method, resource type, action and target of a
      refusal
- [ ] T009 `extensions/backend/invoke.rs` and `mod.rs`: kind and outside cancel; adjust `run` and `call_with`
- [ ] T010 `extensions/backend/unattended.rs`: build the context, run, write a failed run to the extension's log, end the
      session with `session.end()` only. Not `end_running`, which ends things of the extension's open frames; no method on the list leaves
      something running that would need that teardown (the notification it can show is closed by ending the session). The same holds for a host call that finishes after its run was stopped: the bridge of an
      unattended session gets a late-cleanup hook that ends nothing of the extension (today `end_registered` calls
      `end_running`), with a test that stops a run during a long call and checks that a frame's watch survives

## Phase 3: User Story 1 - a tool without a window (P1)

**Independent test**: quickstart steps 2 and 3.

- [ ] T011 [US1] Tests `extensions/agent_tools/tool_tests.rs` and `defs_tests.rs`: a backend tool runs without asking for a
      frame; arguments arrive; a result and an error reach the agent, capped; stopping the turn cancels; the time bound is
      the smaller of run time and `CALL_TIMEOUT`; a development version runs the project's component; arguments that do not fit the input schema come back as an error
      and no component starts
- [ ] T012 [US1] `extensions/agent_tools/defs.rs` and `tool.rs`: the backend branch; the arguments are checked against `inputSchema`
      before the component starts
- [ ] T013 [US1] Tests `extensions/registry/install_backend_tests.rs`: an update that makes a tool backend-served, or adds
      one, is refused without `confirmed`; removing it is not
- [ ] T014 [US1] `extensions/registry/install.rs` and `install_preview.rs`: preview fields (also in `dev::preview`,
      `extensions/dev.rs`) and the rule; regenerate bindings. The fields (`background`, `addsBackground`,
      `addsBackendTools`) are on `InstallPreview` itself: `preview.backend` is absent when the manifest requests no
      run time and no memory
- [ ] T015 [US1] `src/components/extensions/InstallDialog.vue`: the note on a backend tool, the confirmation (in `needsConfirmation`,
      not tied to `preview.backend`); keys in
      `src/i18n/locales/de.json` and `en.json`

## Phase 4: User Story 2 - background runs (P2)

**Independent test**: quickstart steps 4 and 5.

- [ ] T016 [US2] Test `identity/migrations_background_runs_tests.rs`: both tables; the switch is synced, the runs are not; a copy of the
      vault file opened as another device reads neither table's rows
- [ ] T017 [US2] `identity/migrations_background_runs.rs` with the next free migration number; register it, and add `extension_background_runs_no_sync` (not the synced switch) to `TABLES` in
      `local_data/registry.rs` with its kind
- [ ] T018 [US2] Tests `extensions/background_runs/store_tests.rs`: switch, default off, last 20 runs; a removal that arrives by sync deletes
      both, a reinstall starts off; unloading a development version deletes both
- [ ] T019 [US2] `extensions/background_runs/store.rs`; delete this device's rows (filtered by `vault_device_uuid`) in `extensions/registry/purge.rs::run`, which every
      device runs, and in the unload of `extensions/dev.rs` and `dev_unload.rs`
- [ ] T020 [US2] Tests `extensions/background_runs/due_tests.rs` with a given clock: once after opening, again 15 minutes
      after the last start, never two of one extension, one run after a sleep, off means never, disabled, removed, not
      ready or an effective bundle without `backend.background` means never
- [ ] T021 [US2] `extensions/background_runs/mod.rs`: the due rule and the session task, started in
      `instances/session_services.rs` (open, import and create all go through it), ended by the gate's close token
- [ ] T022 [US2] Tests: a running background run is listed, is not keepable and can be ended
      (`extensions/background_tests.rs`); closing the last frame does not end it
- [ ] T023 [US2] `extensions/background.rs`: `ActivityKind::BackgroundRun` and its registry
- [ ] T024 [US2] Tests in `install_backend_tests.rs`: installing with `background` switches it on for this device; an update
      that adds it needs `confirmed`; an update that keeps it leaves the switch as the user set it
- [ ] T025 [US2] `extensions/registry/install.rs`, `install_preview.rs`: the switch and the rule; the dialog line and confirmation
      render from `InstallPreview.background` and `addsBackground`
- [ ] T026 [US2] `extensions/commands/background_runs.rs`: get (declared, enabled, last runs) and set; register them; they are
      not on the bridge
- [ ] T027 [US2] `src/components/settings/extensions/ExtensionBackgroundRunsView.vue` in `ExtensionDetailView.vue` and, for a development version, in
      `ExtensionDevModeView.vue`; the line
      in `InstallDialog.vue`; the kind's label in `ExtensionBackgroundActivityView.vue`; keys in both locales

## Phase 5: Polish

- [ ] T028 [P] Update `specs/110-wasm-extension-backend/contracts/manifest-backend.md` and "Phases" in
      `docs/plans/2026-12-04-wasm-backend-design.md`
- [ ] T029 `extensions::`, `identity::` and `local_data` tests, clippy `--all-targets -- -D warnings`, `cargo fmt --check`, type check, ESLint, format
      check, `python3 .code-checks/check.py`
- [ ] T030 Walk quickstart.md in the app, with a bundle whose component really is called

## Dependencies and delivery

T001 to T003 first. Phase 2 before both stories. US1 and US2 are separate pull requests; US1 alone is useful. Both stories
touch `install.rs` and `install_preview.rs`, so they are not built at the same time.
