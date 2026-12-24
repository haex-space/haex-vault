# Implementation Plan: An extension can ship a backend (WebAssembly, phase 1)

**Branch**: `docs/wasm-backend-design` | **Date**: 2026-12-04 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/110-wasm-extension-backend/spec.md`; agreed design in
[`docs/plans/2026-12-04-wasm-backend-design.md`](../../docs/plans/2026-12-04-wasm-backend-design.md); builds on
[ADR-0004](../../docs/adr/0004-extension-protocol-split.md) and
[ADR-0008](../../docs/adr/0008-extension-bundle-signature-and-sql-authorizer.md).

## Summary

A bundle may carry one WebAssembly component. The frame calls it through one new bridge method; the component calls
the host through one generic import that re-enters the **same** dispatch with the **same** `CallContext` of the frame
that started the call. Everything else in this plan follows from that:

1. **`haex-space/vault-sdk` (own PR, first)**: the `backend` block of the manifest is checked in `haex-bundle` (shape,
   path, world string, resource fields, unknown fields refused), the `haex` tool and the TypeScript manifest type
   learn it, and the client gets `backend.call(name, payload)` over the new bridge method. haex-vault then bumps its
   pin to the merge commit (constitution IV).
2. **haex-vault, Rust, new module `extensions/backend/`**: one wasmtime `Engine` per process; per call a fresh `Store`
   with fuel, an epoch deadline and a memory limiter; the component is read with `read_verified_file_within` (so it is
   re-hashed against the signed list on every start of a call), compiled once per process and kept in memory.
3. **Dispatch (amended 2026-12-12: parity)**: `extension_backend_call` joins the allowlist. The guest's `host.call`
   goes through `dispatch::call` for **every** method of the allowlist except `extension_backend_call`
   (`NOT_FOR_BACKENDS`, one entry, pinned by a test; research R6). Identity, enabled check, permission checks, the
   two-layer SQL check and the permission prompt are the existing code.
4. **Permission prompts need no waiting.** The host answers a missing permission with `1004` and shows the prompt; the
   SDK waits for the answer and repeats the call (`permissionRetry.ts`, up to 8 times). A backend invocation that hit
   a `1004` ends with that `1004`, so the SDK repeats `backend.call` as a new, stateless invocation. No thread waits
   for a person, and the time the user takes counts nowhere (FR-023, see research R7).
5. **Bounds are two small structs** (`RunBounds`, `QueueBounds`) with `DEFAULT` constants in one file; the value a user sets per
   extension is phase 2 and extends `ExtensionLimits` (`registry/limits.rs`) rather than adding tables (research R5); a bounded scheduler (running and waiting counts, device-wide and per extension)
   gives `busy`; a per-extension gate cancels running and waiting calls on update, disable and removal (`cancelled`).
6. **Install** compiles the component and checks it against the world (`instantiate_pre`), so a broken or unfit
   component is refused with a named reason. No component is compiled for an extension that has no `backend` block.
7. **Host calls are bounded (amended 2026-12-12)**: a `HostRunner` runs every method that is not local and quick on a
   worker and lets the invocation's thread leave the wait at the deadline, the cancel flag or the frame's end
   (research R12). The deadline is a shared `InvocationClock` that stands still while a call waits for the user
   (R13). The vault's close sets every cancel flag (R14), so nothing a backend runs or started outlives the session.
8. **Closing the last frame (amended 2026-12-12)**: for an extension with a backend and running activity, the frame's
   close guard asks the user to end it, keep it, or stay (research R15). Kept activity runs without a frame, is listed
   in a new view where the user ends it, and ends at the vault's close. A running invocation always ends with
   `cancelled` when its frame closes.
9. **Disable, update, remove (amended 2026-12-12)**: when a backend call is running, the user is asked to wait, end now or
   cancel; waiting keeps new calls out and lets the running ones finish (research R16).

An Android spike comes **first** (T003): the whole phase assumes wasmtime's compiler runs on the Android vault.

## Technical Context

**Language/Version**: Rust 2021, `rust-version = 1.95` (Tauri 2); TypeScript in the SDK repository.

**Primary Dependencies**: new: `wasmtime` 51 with `default-features = false`, features `runtime`, `cranelift`,
`component-model`, `std` (measured at 5.7 MB stripped on x86_64 Linux, see the design). Dev-only: `wasmtime`'s `wat`
feature, so tests write components as text. In the SDK: nothing new. Existing and reused: `haex-bundle` (pin bump),
`serde_json`, `tokio` (`spawn_blocking`, already the call path of `extension_bridge_call`).

**Storage**: none new. A manifest's resource request is recorded by being part of the stored, signed manifest (the
registry already stores it with the bundle); there is no table in this phase. The compiled component lives in memory for
the process; there is no on-disk cache (research R4).

**Testing**: `cargo test` with `*_tests.rs` next to each module (repository convention). Components for the tests are
WAT text in `backend/fixtures/`, compiled by the test, so no wasm toolchain is needed to run them. A bypass corpus test
runs the same cases through the frame path and the backend path (SC-003). One rig scene on desktop; Android after the
spike (SC-008). SDK: vitest and the crate's own tests. Every cargo and pnpm command runs through the Nix devShell
(`nix develop --command`, cargo via `scripts/with-nix-host-bridge.sh`), as the repository's spaex fragment asks.

**Target Platform**: desktop (Linux, macOS, Windows) first; Android within the phase (SC-008); iOS not a target.

**Project Type**: desktop and mobile app (Tauri 2) plus a change in a second repository (vault-sdk).

**Performance Goals**: a trivial call (echo) adds under 5 ms over the bridge round trip once the component is compiled;
the first call after a process start pays compilation (measured in T055, recorded in research R4). A backend that never
returns ends within 1 s of the wall-clock limit at the latest, with `timeout` or, for pure computation, `out_of_cpu` (SC-002).

Android example on a Pixel 11 (debug build, T056): first `echo` took 1035 ms including compilation; later calls took
24–38 ms including the page's bridge round trip. These observations do not measure post-compile runtime overhead against
the goal above. The runtime's APK-size estimate remains about 3.95 MB from the spike; it was not remeasured in a release
APK (research R11).

**Constraints**: no limit may depend on the guest's cooperation; the bridge handlers are blocking (they run in
`spawn_blocking`), so the runtime is wasmtime's synchronous API, not the async one. Payload and result at most 4 MiB.
A blocking thread cannot be killed, so a bounded wait means the invocation leaves it and the worker ends by its own
bound (R12); a native picker of the operating system cannot be closed by the host (R13).

**Scale/Scope**: a handful of extensions with a backend per vault; at most 4 invocations running device-wide and 2 per
extension, 32 waiting device-wide and 4 per extension (research R5).

## Constitution Check

_GATE: passed before research; re-checked after design._

| Principle                                       | Verdict | Note                                                                                                                                                                                                                                                       |
| ----------------------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                            | Pass    | The test fixtures are WAT text with no key material.                                                                                                                                                                                                       |
| II. No local absolute paths                     | Pass    | No path in committed config; fixtures are repository-relative.                                                                                                                                                                                             |
| III. Device-independent identity                | Pass    | Nothing identifies a project by path.                                                                                                                                                                                                                      |
| IV. Cross-repo references pin immutable revs    | Pass    | The vault-sdk change lands first; haex-vault pins the merge commit by full SHA, as for the existing `haex-bundle` pin. A branch or `HEAD` is never used. Stage A below is the prerequisite.                                                                |
| V. External sources opt-in                      | Pass    | No harness source added.                                                                                                                                                                                                                                   |
| VI. Self-modifying instructions review-gated    | Pass    | No instruction, skill or permission file changes outside a reviewed PR.                                                                                                                                                                                    |
| VII. Relay unavailability never blocks local    | Pass    | A backend call touches no relay.                                                                                                                                                                                                                           |
| VIII. No concealment instructions               | Pass    | Refusals are logged and shown, never hidden.                                                                                                                                                                                                               |
| Workflow: ADR for decisions touching principles | Note    | The decision "extension backends are WebAssembly and never native" shapes the extension security model. It gets ADR-0030 (T002), as ADR-0004 and ADR-0008 did for their parts.                                                                             |
| Phasing discipline (spaex `phasing-discipline`) | Pass    | The project's planning docs define no phase sequence that places this work later. The extension host, bridge, bundle format and permission model it builds on are in daily use. The one prerequisite that is not is wasmtime on Android, which T003 gates. |
| Workflow: PR from a topic branch, no squash     | Pass    | One PR per repository; commits follow Conventional Commits.                                                                                                                                                                                                |

Post-design re-check: unchanged. The one new trust assumption is wasmtime itself (research R1); it is named in the ADR.
Re-checked for the amendment of 2026-12-12 (parity, bounded host calls, end at close): unchanged. It adds no secret, path,
relay dependency or instruction file, and the ADR-0030 addendum records the changed decision (the backend method list).

## Project Structure

### Documentation (this feature)

```text
specs/110-wasm-extension-backend/
├── plan.md              # This file
├── research.md          # Phase 0: decisions R1–R16
├── data-model.md        # Phase 1: manifest block, invocation, limits, error classes, in-memory state
├── quickstart.md        # Phase 1: build a test backend, run the checks
├── contracts/
│   ├── backend-world.wit        # the interface between host and component
│   ├── manifest-backend.md      # the `backend` block and its refusals (SDK PR + install)
│   └── bridge-backend.md        # `extension_backend_call`, `host.call`, the backend method list, errors
└── tasks.md             # Phase 2 ($speckit-tasks; not created here)
```

### Source Code (repository root)

```text
src-tauri/
├── Cargo.toml                                  # + wasmtime 51 (minimal features); dev: `wat`
└── src/extensions/
    ├── backend/                                # NEW
    │   ├── mod.rs                              # BackendRuntime (held by ExtensionHost); public surface
    │   ├── limits.rs                           # the fixed defaults, one file
    │   ├── error.rs                            # InvocationError classes and their BridgeError mapping
    │   ├── runtime.rs                          # Engine, epoch ticker, compiled-component cache (in memory)
    │   ├── install_check.rs                    # compile + instantiate_pre against the world, refusal reasons
    │   ├── invoke.rs                           # one invocation: Store, fuel, deadline, memory, `handle`
    │   ├── host_call.rs                        # the `host.call` import: dispatch, 1004 rule
    │   ├── host_runner.rs                      # NEW (amendment): inline list, worker, bounded wait (R12, R13)
    │   ├── clock.rs                            # NEW (amendment): shared invocation deadline, paused while the user answers
    │   ├── scheduler.rs                        # running/waiting bounds, round robin, `busy`
    │   ├── gate.rs                             # per-extension gate: cancel and drain on update, disable, remove
    │   ├── world.wit                           # copy of contracts/backend-world.wit (compiled in)
    │   ├── fixtures/*.wat                      # test components (echo, loop, grow, host-call, recursion, …)
    │   └── *_tests.rs                          # one per module
    ├── bridge/
    │   ├── allowlist.rs                        # + `extension_backend_call`
    │   ├── backend_methods.rs                  # NEW: `NOT_FOR_BACKENDS` (one entry) + parity tests (R6)
    │   ├── blocking.rs                         # + `WaitScope` (thread-local) and `user_wait` for the dialogs (R13)
    │   ├── methods.rs                          # `dialog_confirm`: its wait goes through `user_wait`
    │   └── dispatch.rs                         # + `call_as_backend` (exception check, then `call`)
    ├── background.rs                           # NEW (amendment): `background_activity`, the change event, list and end commands (R15)
    ├── commands/frames.rs                      # `extension_frame_close` gains `keep` (R15)
    ├── commands/{manage,install}.rs            # `running_work`, `running` mode on disable, remove, update (R16)
    ├── fs/dialogs.rs                           # the `Dialogs` calls run inside `user_wait` (R13)
    ├── remote_storage_dialog.rs, encrypted_folder_choose.rs   # their `recv_timeout` goes through `user_wait`
    ├── bundle/manifest.rs                      # + `backend: Option<BackendDecl>` read from the verified manifest
    ├── error.rs                                # + codes for `no_backend`, `busy`, `cancelled`, … (R9)
    ├── host.rs                                 # + `backends: BackendRuntime`
    └── registry/{install.rs,remove.rs,lifecycle.rs}   # install check; gate cancel on update, disable, remove

haex-space/vault-sdk (separate repository, own PR, lands first)
├── crates/haex-bundle/src/backend.rs           # `check_backend`, called from `assert_valid_manifest`
├── crates/haex-bundle/src/verify.rs            # + the call, and the component path must be a bundle file
├── src/ (TypeScript)                           # manifest type, `backend.call(name, payload)`
└── docs / CHANGELOG                            # contract text, release
```

**Structure Decision**: one new module `extensions/backend/` beside `bridge/` and `registry/`, because the backend is
neither a bridge method nor part of the registry: it is a runtime both of them call. The only edits to existing files
are one allowlist entry, one small exceptions file, one function in `dispatch.rs`, one field in `manifest.rs` and
`host.rs`, error codes, three call sites in the registry, and (amendment) the three dialog waits, `fs/dialogs.rs` and
`app_setup` (the close hook). The split of `allowlist.rs` (over 500 lines on purpose) stays as it is.

### Delivery stages

- **A. haex-vault**: everything under `src-tauri/` above, pin bump, ADR-0030, rig scene.
- **B. vault-sdk** (its own spec and PR, by that repository's constitution): `check_backend`, tool, types, `backend.call`.
  It lands and is released before A's pin bump; A can be developed against a local path override in a draft branch only,
  never committed.
- **Order inside A**: spike (T003) → limits and error classes → runtime and install check → invoke and host call →
  scheduler and gate → bridge entry and manifest field → registry hooks → rig scene → Android.
- **Amendment (2026-12-12), after the above landed**: invocation clock → host runner and inline list → parity
  (`NOT_FOR_BACKENDS`, tests) → user waits and the three dialogs → close hook → inventory of blocking methods →
  per-method parity table test → rig scene additions. It is a change of the merged phase 1, so it is its own PR on top
  of A (PR P, tasks T063-T082).
- **Frame close (R15), PR Q**, after P: host activity set and event → `extension_frame_close(keep)` → list and end
  commands → close guard with choices → activity view. Frontend and Rust in one PR; it can be split by the first task if
  the view grows.

## Complexity Tracking

No constitution violation. Four choices add weight on purpose and are recorded so a reviewer can challenge them:

| Choice                                                                                                  | Why needed                                                                                                                                    | Simpler alternative rejected because                                                                                                                        |
| ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A `HostRunner` with a worker thread per non-inline host call (amendment)                                | With every method open to a backend, a host call can block on the network, a mail server or a person; the deadline must hold anyway (FR-026). | Passing the deadline into about 60 `block_on` sites and three dialogs is a larger diff for the same guarantee, and a method added later would be unbounded. |
| A host-side activity set with a change event, plus a frontend close guard with choices (amendment, R15) | The question must be asked before the tab closes, the guard is synchronous, and the activity lives in five registries.                        | Asking in the host at `extension_frame_close` comes too late (the tab is gone); polling at close time does not fit the synchronous guard.                   |
| A shared `InvocationClock` (amendment)                                                                  | FR-028: the clock stands still while a call waits for the user, and every reader of the deadline must see the moved value.                    | A fixed `Instant` copied into the epoch callback, the scheduler and the context cannot be extended after it was captured.                                   |
| A per-extension gate with cancel and drain (`JobRegistry::cancel_owned_by` evaluated, research R8)      | FR-020: no run may mix versions, and removal must stop its code.                                                                              | Letting running calls finish keeps removed code alive; cancelling without draining lets an update start while an old call still holds the old build.        |
