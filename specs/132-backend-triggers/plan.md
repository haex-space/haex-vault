# Implementation Plan: Background runs and agent tools for extension backends

**Branch**: `docs/132-backend-triggers` | **Spec**: [spec.md](spec.md)

## Summary

A backend can serve an agent tool without a frame, and can run in the background every 15 minutes on devices where that is
switched on. Both are the existing backend call with a session that no frame reaches and that never asks
([research.md](research.md)). The manifest keys need a change in vault-sdk first.

## Technical Context

**Language**: Rust (host), Vue 3 / TypeScript (settings, install dialog), Rust + TypeScript in vault-sdk (`haex-bundle`)

**Dependencies**: existing only: `wasmtime`, `haex-crdt`, `tokio`, `ts-rs`

**Storage**: two tables, the switch synced per device and the run records device-local ([data-model.md](data-model.md))

**Testing**: `cargo test` next to the modules, tests first and seen to fail, with the fixture components of spec 110

**Constraints**: a run without a frame raises no question and no dialog, and ends with the vault session

## Constitution Check

`.specify/memory/constitution.md`: no secrets and no local paths in the files; the vault-sdk revision is pinned by its full
commit id (IV); no external source is added. Passes, before and after the design.

## Reuse

**Reused as it is**

- `backend::run_call` path: `backend/gate.rs`, `backend/source.rs`, `backend/host_call.rs`, `backend/host_runner.rs`,
  `backend/effective.rs` (bounds), `backend::log_failure`.
- `backend/dev_source.rs` for development versions.
- `registry/effective.rs::effective_bundle` for the bundle a run uses.
- `ExtensionTool::answer` and its cap (`agent_tools/tool.rs`).
- `SettingsGroup`, `SettingsRow`, `ShadcnSwitch`; `ExtensionBackgroundActivityView.vue` for the running list.

**Extended**

- `backend/invoke.rs::run_for_frame`: takes the invocation kind. Callers: `run`, `backend::run_call`.
- `backend::run_call` (`backend/mod.rs`): takes kind and an optional outside cancel; a background run takes no scheduler slot.
  Callers: `call_with`.
- `bridge/frames.rs::FrameSession`: an `unattended` flag and a constructor that does not register.
- `CallContext`: one accessor for temporary decisions; an unattended session gets the denials only.
- `backend/host_call.rs`: an unattended run logs what was refused.
- `local_data/registry.rs`: the run table.
- `instances/session_services.rs`: starts the task.
- `ExtensionDevModeView.vue`: the background switch of a loaded development version (it has no detail view).
- `bridge/dispatch.rs`: no question for an unattended session; `bridge/backend_methods.rs`: the list of R3.
- `agent_tools/tool.rs` and `defs.rs`: a tool served by the backend; no frame is asked for.
- `bundle/manifest.rs` (`BackendDecl`, `ManifestTool`): the two keys.
- `registry/install.rs`, `install_preview.rs`: switch on at install, ask again when an update adds background runs or a
  backend tool. `registry/purge.rs`, `dev.rs`, `dev_unload.rs`: delete this device's rows.
- `extensions/background.rs::ActivityKind`: `BackgroundRun`, never keepable.

**New**

- `extensions/backend/unattended.rs`: build the session and run one invocation. No candidate: every caller today has a frame.
- `extensions/background_runs/` (`mod.rs` the task and due rule, `store.rs` the two tables): no scheduler of periodic work per
  extension exists; the `start_after_open` tasks run once.
- `extensions/commands/background_runs.rs`: read and switch.
- `identity/migrations_background_runs.rs`.
- `components/settings/extensions/ExtensionBackgroundRunsView.vue`.

## UI Building Blocks

**Reused as it is**: `SettingsGroup`, `SettingsRow`, `ShadcnSwitch` (on or off, applies at once), the toast of a failed
command.

**Extended**: `components/extensions/InstallDialog.vue`: a line "runs in the background", a tool served by the backend says it needs no window, and the existing
confirmation covers a new one; `ExtensionBackgroundActivityView.vue`: the label of the new kind.

**New**: `ExtensionBackgroundRunsView.vue`, a settings part of one extension, not a shared building block; no line in
`DESIGN.md`.

## Project Structure

```text
src-tauri/src/extensions/{backend/unattended.rs, background_runs/, commands/background_runs.rs}
src-tauri/src/identity/migrations_background_runs.rs
src/components/settings/extensions/ExtensionBackgroundRunsView.vue
specs/132-backend-triggers/{research,data-model,quickstart}.md, contracts/
```

## Order of delivery

1. vault-sdk: the two keys. 2. haex-vault: unattended run and backend tools (User Story 1). 3. haex-vault: background runs
   (User Story 2).
