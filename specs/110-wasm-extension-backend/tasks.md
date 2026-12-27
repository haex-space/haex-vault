# Tasks: An extension can ship a backend (WebAssembly, phase 1)

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/backend-world.wit](contracts/backend-world.wit), [contracts/manifest-backend.md](contracts/manifest-backend.md),
[contracts/bridge-backend.md](contracts/bridge-backend.md), [quickstart.md](quickstart.md)

**Where**: stage A is the haex-vault repository, stage B is `haex-space/vault-sdk` (own spec and pull request there, by
that repository's constitution), stage C is the rig and the Android device. Paths are relative to the repository the stage
names. Rust paths start at `src-tauri/`.

**Tests**: required (the constitution asks for tests with a behavior change, and the spec's success criteria are tests).
Written first and seen to fail. Rust tests live in `*_tests.rs` files next to the module, never inline, registered like
`capabilities_tests` in `src-tauri/src/extensions/mod.rs`. The components the tests run are built from WebAssembly text
by the helper of T009, so no wasm toolchain is needed.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Tooling runs in the repository's Nix devShell (spaex fragment `haex-vault-devshell-commands`): `node`, `pnpm`,
`prettier` and `cargo` exist only there, and cargo needs the host bridge. Format every touched Markdown, JSON and
TypeScript file with `nix develop --command pnpm exec prettier --write <paths>` before committing (`pnpm format:check`
is a CI check; a fresh worktree first needs `nix develop --command pnpm install --frozen-lockfile`). Commits are
Conventional Commits, English, short, with no tool or model attribution lines, and the same holds for pull request
descriptions. A pull request merges with rebase-merge or a merge commit, never squash. Cargo builds run in the
memory-limited scope used by the sibling specs (`quickstart.md` of spec 108), through the devShell and the host
bridge: `CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_INCREMENTAL=0 systemd-run --user --scope -q -p MemoryMax=10G -p
MemorySwapMax=0 nix develop --command scripts/with-nix-gl.sh cargo test --manifest-path src-tauri/Cargo.toml
--lib -j 1 <filter>`. wasmtime's compiler is heavy to build: ask before raising the limit. The package is named `haex`.
Before a task authors a new named function, struct or module, consult the graph (`graphify query "<intent>"`, spaex
fragment `graphify-first-authoring`); the candidates already evaluated for this spec are in `research.md` R5 and R8.

**Stories** (spec.md): US1 the frame calls its backend and gets an answer · US2 the backend can do only what its extension
may do · US3 a broken or hostile backend cannot hurt the vault · US4 an author declares and ships the backend.

## Pull requests (plan.md, "Delivery stages")

| PR  | Tasks                | Delivers                                                                                                                                    |
| --- | -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| H   | T001                 | This spec's documents (design, spec, plan, tasks); docs only, merged first                                                                  |
| A   | T002-T043, T053-T061 | The host: runtime, call path, rights, bounds, install check, hooks; pin bump after PR B; tuning, Android and rig (T055-T057) on this branch |
| B   | T044-T052            | `haex-bundle` check, `backend.call` in the SDK, template crate; lands and is released before A's pin bump (T053)                            |
| P   | T063-T082            | Amendment of 2026-12-12 (parity, bounded host calls, end at close); one PR on top of the merged A, branch `spec-110-backend-bridge-parity`  |
| Q   | T083-T103            | Closing the last frame: ask, end or keep, activity list (US5, research R15); Rust and frontend, on top of P                                 |

A and B run in parallel up to T053. T053 needs B merged and released; until then A builds against a local path override
that is never committed (constitution II, IV). T055-T057 need A and B and a device.

---

## Phase 1: Setup (stage A)

- [x] T001 Push `docs/wasm-backend-design` and open pull request H (docs only: the design, spec 110, its checklist,
      plan, research, data model, contracts, quickstart, tasks). Merge it with rebase-merge before the code PR is
      opened. The number 110 is deliberate: 109 is spec 109-extension-file-streaming.
- [x] T002 Create the worktree for stage A:
      `git worktree add .worktrees/110-wasm-backend -b feat/110-wasm-backend --no-track origin/main` (check that
      `git log origin/main..HEAD` is empty in the checkout you start from; if PR H is not merged yet, base the worktree on
      `docs/wasm-backend-design` instead). Work in it from now on; run `nix develop --command pnpm install --frozen-lockfile` there once if you use `pnpm exec`.
- [x] T003 **Android spike (research R11), before anything else is built.** In a scratch crate outside the repository
      (not committed), depend on `wasmtime` 51 with `default-features = false`, features `runtime`, `cranelift`,
      `component-model`, `std`; build it for `aarch64-linux-android` with the repository's NDK setup (`.cargo/config.toml`,
      the toolchain the Android build already uses); run a component with an echo and a loop on a device or emulator
      (`adb push`, `adb shell`). Record in `specs/110-wasm-extension-backend/research.md` R11: whether the compiler runs,
      the size added to the binary, the time to compile and to instantiate. If the compiler does not run, try the
      `pulley` interpreter and record that; then **stop and ask the operator** whether Pulley is acceptable before T004
      onward, because SC-008 changes.
- [x] T004 Add the dependency in `src-tauri/Cargo.toml`: `wasmtime = { version = "51", default-features = false,
features = ["runtime", "cranelift", "component-model", "std"] }` in the target block for desktop and Android (not
      iOS), with a comment that says why each feature is on and that the compiler is on purpose (R1, R4); and in
      `[dev-dependencies]` the crate `wat` (the test components are written as text). Run `cargo audit` if installed and record the result
      in the pull request. Build once to see that it links.
- [x] T005 [P] Write ADR-0030 `docs/adr/0030-extension-backends-are-webassembly.md` (same shape as ADR-0004 and
      ADR-0008): decision (a backend is a WebAssembly component, run by haex-vault, no rights beyond its extension's
      manifest; native code is out, in-process or as a helper), rationale (the vault process holds the database key, the
      identity seed and credentials; a signature names an author and limits nothing; iOS and Android do not allow
      executing downloaded code), consequences (a second repository change, a new trusted dependency, authors compile to
      `wasm32-unknown-unknown` and turn the module into a component), status `accepted`, date 2026-12-04. Link it from the design and the spec.

---

## Phase 2: Foundational (blocks every story)

**Goal**: the pieces every story uses exist and are tested on their own: limits as a value, the error classes, the world,
the test components, the engine with its ticker, and the lazy runtime in the host.

**Independent Test**: `cargo test --lib extensions::backend` with the tests of T006, T008, T010, T012.

- [x] T006 [P] Write `src-tauri/src/extensions/backend/error_tests.rs` first and register it: every class of
      `InvocationError` maps to the code and `details.class` of research R9 (`no_backend` 8001, `timeout`, `out_of_cpu`,
      `out_of_memory`, `result_too_large`, `busy` all 7000, `invalid_payload` and `invalid_result` 3001,
      `backend_failure` 3100, `cancelled` 3101); `permission_denied` and a prompt-required error keep the code and
      details of the host call they came from; no message contains a table, file or extension name. See it fail.
- [x] T007 Create `src-tauri/src/extensions/backend/mod.rs` (declare the modules as they appear, `pub mod backend;` in
      `src-tauri/src/extensions/mod.rs`), `backend/limits.rs` and `backend/error.rs`. `limits.rs`: two small structs, each with a `DEFAULT`
      associated constant, no loose constants. `pub struct RunBounds` (what one call may use) with `wall_clock: Duration`,
      `memory_bytes: usize`, `fuel: u64`, `host_call_fuel: u64`, `max_payload: usize`, `max_result: usize`,
      `max_component: usize`; `RunBounds::DEFAULT` = 10 s, 64 MiB, 10 000 000 000, 10 000, 4 MiB, 4 MiB, 25 MiB (research R5).
      `pub struct QueueBounds` (how many calls may run and wait) with `running_device`, `running_per_extension`,
      `waiting_device`, `waiting_per_extension`; `QueueBounds::DEFAULT` = 4, 2, 32, 4. The epoch tick (10 ms) is an engine
      detail, a `const EPOCH_TICK` in `runtime.rs`, not a bound. The names avoid a third `Limits` next to `ExtensionLimits`
      and `sql::exec::Limits`: in phase 2 the user's value per extension arrives as fields of those two (research R5), and
      `RunBounds` is then built from them, capped by the device ceiling and the pool. Every function that enforces a run bound takes
      `&RunBounds`, so tests pass short ones. `error.rs`: the
      enum of FR-017 plus `Unverified` (the component failed its hash check; maps to `backend_failure`), and
      `fn into_bridge(self) -> BridgeError`. In `src-tauri/src/extensions/error.rs` add `BackendFailed = 3100` and
      `Cancelled = 3101` to `ExtensionErrorCode` with doc comments. Make T006 pass.
- [x] T008 [P] Write `src-tauri/src/extensions/backend/world_tests.rs` first: the file `backend/world.wit` is
      byte-identical to `specs/110-wasm-extension-backend/contracts/backend-world.wit` (read the contract through
      `CARGO_MANIFEST_DIR/../specs/...` at test time) and names what the runtime links (the package, `call` and `handle` with their types). See it fail.
- [x] T009 Copy the contract to `src-tauri/src/extensions/backend/world.wit`. Create
      `src-tauri/src/extensions/backend/fixtures.rs` (`#[cfg(test)]`): a helper that builds a component from WebAssembly
      text for the world, wrapping a core module with `memory`, a bump `realloc`, and `handle` lowered with the canonical
      ABI (`handle` takes `(ptr, len)` and returns a pointer to a return area `{u8 tag at 0, i32 ptr at 4, i32 len at 8}`;
      tag 0 is `ok`, 1 is `err`; `host.call` lowers to `(mptr, mlen, pptr, plen, retptr)`). One public function per
      behavior: `echo()` (returns the invocation text), `counter()` (a global counter, returns its value as JSON then
      increments), `forever()`, `grow()` (grows memory in a loop), `returns_err(msg)`, `returns_text(text)`,
      `traps()`, `calls_host(method, params)` (calls `host.call` with those fixed strings, returns `ok` with the result
      or `err` with the error text), `calls_host_twice(a, b)`, `calls_host_in_loop(method, params)`. Each returns the
      bytes of the component (`wat::parse_str`). A test in `fixtures_tests.rs` per function proves it is a valid component
      and `echo` echoes. Doc comment: the layout above.
- [x] T010 [P] Write `src-tauri/src/extensions/backend/runtime_tests.rs` first: `BackendRuntime::prepare` accepts the
      echo component; rejects bytes that are not a component with `Invalid`; rejects a component that lacks `handle`
      (use a hand-written text component with another export) and one that imports a function the world does not
      provide, both with `DoesNotFit`; two `prepare` calls of the same bytes return the same `Arc` and `compiled_count()` stays 1 (cache by SHA-256);
      `forget(hash)` drops the entry; the ticker thread advances the engine epoch (`engine.increment_epoch` is
      called every `EPOCH_TICK`; read it through a test hook) and stops when the runtime is dropped. See it fail.
- [x] T011 Create `src-tauri/src/extensions/backend/runtime.rs`: `BackendRuntime { engine, cache, ticker }`.
      `BackendRuntime::new(queue: QueueBounds)` builds an `Engine` with `consume_fuel(true)`, `epoch_interruption(true)`,
      `wasm_component_model(true)`, no threads, no memory64, and starts one ticker thread that sleeps `EPOCH_TICK` and
      increments the epoch until a stop flag is set (`Drop` sets it and joins). `prepare(&self, bytes: &[u8]) ->
Result<Arc<Prepared>, PrepareError>`: key the cache on SHA-256 of the bytes; compile with `Component::new`, link
      the `host` interface with a placeholder import (the real one is T034), `instantiate_pre`, and map errors to
      `PrepareError::{Invalid, DoesNotFit}`; `forget(hash)`, and `compiled_count()` (how many components were compiled, for tests). The host side is linked by name
      (`haex:backend/host@0.1.0`, `call`) and the type of the export `handle` is checked with the component types of
      wasmtime, so no `bindgen!` is needed; `backend/caller.rs` holds the store data and the memory limiter.
      Make T008 and T010 pass.
- [x] T012 [P] Write `src-tauri/src/extensions/host_tests.rs` additions first (the file exists; add to it): a
      fresh `ExtensionHost` has not created a backend runtime (no ticker thread: assert through a `runtime_started()`
      accessor), and the first `host.backends()` creates exactly one (FR-022, SC-006). See it fail.
- [x] T013 In `src-tauri/src/extensions/host.rs` add `backends: OnceLock<BackendRuntime>` with
      `pub fn backends(&self) -> &BackendRuntime` (creates it with `QueueBounds::DEFAULT` on first use) and
      `pub fn backends_started(&self) -> bool`. Make T012 pass.

---

## Phase 3: User Story 1 - The frame calls its backend and gets an answer (Priority: P1)

**Goal**: an extension with a backend can be called from its frame by name with a JSON payload and returns a JSON result
or a typed error. The host function is still a stub that answers "not supported"; US2 makes it real.

**Independent Test**: `cargo test --lib extensions::backend::invoke` and `extensions::bridge::backend_call` (quickstart 1);
the echo component answers, the counter shows no memory between calls.

- [x] T014 [P] [US1] Write `src-tauri/src/extensions/backend/invoke_tests.rs` first (use the `CallContext` test helper of
      `bridge/dispatch_tests.rs`; if it is private, move it to a `pub(in crate::extensions) mod test_support` and use it
      from both): `echo` returns the payload as the result (acceptance 1.1); `counter` called twice returns 1 both times
      (1.2, SC-005); `returns_err("x")` gives `backend_failure` with the message, `traps()` gives `backend_failure`, and
      the next call of `echo` still works (1.3); a component that returns text that is not JSON gives `invalid_result`;
      a result over `max_result` gives `result_too_large`; a payload over `max_payload` gives `invalid_payload` and the
      component is not run (use a `RunBounds` with 1 KiB payload and result bounds). See them fail.
- [x] T015 [P] [US1] Write `src-tauri/src/extensions/bridge/backend_call_tests.rs` first: `extension_backend_call` is
      in `METHODS` with its module; for an extension without a `backend` block it answers 8001 with
      `details.class = "no_backend"` (1.4); the same for a `FrameSource::DevServer` session; a disabled extension answers
      8002 before any component is read; `operation` missing, not a string, empty or over 128 characters, or `params` not an
      object, answers 3001 `invalid_payload`. See them fail.
- [x] T016 [US1] In `src-tauri/src/extensions/bundle/manifest.rs` add `pub struct BackendDecl { component, world,
resources }` and `BackendResources { wall_clock_ms, memory_mib, fuel }` (all `Option<u64>`), the field
      `Manifest.backend: Option<BackendDecl>`, and a reader `backend(manifest)` next to `tools` and `openers` that treats
      an absent, `null` or wrong-typed block as none (the format already checked it). Extend
      `bundle/manifest_tests.rs`: a manifest with the block gives the decl, without it `None`, a wrong-typed block gives
      `None`. Make them pass.
- [x] T017 [US1] Create `src-tauri/src/extensions/backend/source.rs`:
      `pub fn load(ctx: &CallContext, bounds: &RunBounds) -> Result<Arc<Prepared>, InvocationError>`. Steps: the bundle id is
      `ctx.session.source.bundle()` (none, a dev frame, gives `NoBackend`); read the stored manifest's `backend` decl for
      that bundle (find how `registry/start.rs` and `registry/declared_view.rs` read the stored manifest and reuse it; add a
      small function there only if none returns the `Manifest`); none gives `NoBackend`; read the component with
      `bundle::store::read_verified_file_within(q, bundle_id, &decl.component, bounds.max_component)` inside
      `ctx.db.read_blocking`; a hash mismatch or a missing blob gives `Unverified`; then `ctx.host.backends().prepare`.
      Tests in `source_tests.rs` (use `registry/lifecycle_test_support.rs` to store a bundle): a stored bundle with the
      echo component loads; one without a block gives `NoBackend`; tampering the stored blob gives `Unverified` (FR-004,
      SC-007); the second load of the same component does not compile again (count through `prepare`'s cache hit).
- [x] T018 [US1] Create `src-tauri/src/extensions/backend/invoke.rs`: `pub fn run(prepared: &Prepared, ctx: &CallContext,
bounds: &RunBounds, deadline: Instant, name: &str, payload: &Value) -> Result<Value, InvocationError>`. Check the
      serialized payload against `bounds.max_payload` first; build the invocation JSON
      `{"kind":"call","name":..,"payload":..}`; create a `Store` whose data holds the context handles, the deadline and
      `StoreLimits` (`memory_size(bounds.memory_bytes)`, one instance, bounded tables); `set_fuel(bounds.fuel)`; set the
      epoch deadline from `deadline` in ticks and an `epoch_deadline_callback` (the cancel flag arrives with T042; until
      then it only returns `Trap`); instantiate from the `InstancePre`, call `handle`, map `Ok(text)`: check length against
      `max_result`, parse JSON; `Err(text)` gives `BackendFailure(text)`; a trap is classified by its `Trap` code (fuel gives
      `OutOfCpu`, epoch gives `Timeout`, an out-of-memory growth failure gives `OutOfMemory`, anything else
      `BackendFailure("the backend stopped")` without internals). The `host.call` import is a stub that returns the JSON
      error string of "not supported" (8000). If `Store<T>` refuses a lifetime-bound `T`, hold cloned handles (all fields of
      `CallContext` are cheap handles) in a `BackendCaller` struct. Make T014 pass.
- [x] T019 [US1] In `src-tauri/src/extensions/backend/mod.rs` add `pub const MODULE` and
      `pub fn call(ctx: &CallContext, params: &Value) -> Result<Value, BridgeError>`: validate `params` (T015), compute
      `deadline = now + bounds.wall_clock` (queue time joins in US3), call `source::load`, then `invoke::run`, and map
      `InvocationError` with `into_bridge`. In `src-tauri/src/extensions/bridge/allowlist.rs` add the entry
      `Method { name: "extension_backend_call", handler: backend::call, module: backend::MODULE }`. Make T015 pass.
- [x] T020 [P] [US1] In `specs/017-extension-host/contracts/bridge.md` (the table of methods, §Methoden) add the row for
      `extension_backend_call` with the parameters and the pointer to
      `specs/110-wasm-extension-backend/contracts/bridge-backend.md` for errors and rules.

**Checkpoint**: US1 works against fixtures: the frame path returns results and typed errors; the host function is a stub.

---

## Phase 4: User Story 2 - The backend can do only what its extension may do (Priority: P1)

**Goal**: every host request of a backend is checked like the same request of its frame, with no extra right, a prompt
that is the same dialog, no recursion, and a log of refusals.

**Independent Test**: `cargo test --lib extensions::bridge::backend_methods` and `extensions::backend::host_call`; the
corpus gives the same outcome through the frame and through a component (SC-003).

> **Superseded 2026-12-12 (T021-T023, T027):** the list of 13 methods and the cases that expect 8000 for a window,
> filesystem or shell method describe the first version. Parity (spec FR-009, FR-010, FR-025) replaces them: T066-T069.
> The checked boxes stay as the history of what shipped.

- [x] T021 [P] [US2] Write `src-tauri/src/extensions/bridge/backend_methods_tests.rs` first: every name of
      `BACKEND_METHODS` exists in `METHODS`; `extension_backend_call` is not in the list (FR-024); the list equals exactly
      the set of the table in `contracts/bridge-backend.md` (hard-code the 13 names in the test); no method of the list
      belongs to the modules `header`, `openers`, `shell`, `mail`, `peers`, `model_jobs`, `passwords`, `contacts`,
      `remote_storage`, `encrypted_folder`, or the `filesystem`, `web` and `notifications` groups. See it fail.
- [x] T022 [US2] Create `src-tauri/src/extensions/bridge/backend_methods.rs` with `pub static BACKEND_METHODS: &[&str]` (the
      13 methods of the contract table: `extension_database_query`, `_execute`, `_transaction`,
      `extension_permissions_check_database`, `extension_web_storage_get_item`, `_set_item`, `_remove_item`, `_clear`,
      `_keys`, `extension_logging_write`, `extension_logging_read`, `extension_get_info`, `extension_context_get`; the
      count must equal the table of the contract) and the criteria of the contract as the module comment.
      In `bridge/dispatch.rs` add `pub fn call_as_backend(ctx, method, params)`: a method not in the list answers
      `BridgeError::not_supported()`, otherwise `call(ctx, method, params)`. Register both files. Make T021 pass.
- [x] T023 [P] [US2] Write `src-tauri/src/extensions/backend/host_call_tests.rs` first, the bypass corpus of SC-003 (use
      `calls_host`): for each case run it through the frame path (`dispatch::call`) and through a backend component and
      assert the same error code: a method not on the list (`extension_filesystem_read_file`, a shell method) gives 8000; a
      window method (`extension_dialog_confirm`) gives 8000; a read of a core table gives the same refusal as the frame
      gets; a read of a foreign extension's table without a grant gives 1004 on both paths and, once the permission
      store has the grant (use the store helpers of `bridge/foreign_tables_tests.rs`), the same result on both; a payload
      that names another extension's id in its params (for `extension_web_storage_get_item`) still reads only the
      caller's own data. A case that passes through the frame and is refused through the backend (or the reverse) fails
      the test. See it fail.
- [x] T024 [US2] In `src-tauri/src/extensions/backend/host_call.rs` implement the import: parse `params` as JSON (an
      invalid string answers the 3001 error JSON), call `call_as_backend(&ctx, method, &params)`, serialize `Ok` as the JSON
      result and `Err(BridgeError)` as the JSON error string `{code, message, details?}`; after the call return check the
      deadline and the cancel flag (trap `Timeout` / `Cancelled`) and charge `bounds.host_call_fuel`; remember the first
      error whose code is 1004 or 1002 in the store data. Replace the stub of T018 with it. Make T023 pass.
- [x] T025 [P] [US2] Add to `invoke_tests.rs` first the prompt rule of research R7: (a) a component that calls a method that
      needs an ungranted permission and then returns `err`: `run` returns the 1004 error with the host call's details, not
      `backend_failure`, and the permission state holds one open question for that extension (`host.permissions`); (b) the
      same component after the grant: returns the result; (c) after a stored denial: ends with 1002; (d) a component
      that returns `ok` although a host call raised 1004: the result is returned; (e) `calls_host_twice(write, ask)`: a
      repeat after the grant writes the row twice (the author rule; assert the count is 2). See them fail.
- [x] T026 [US2] In `invoke.rs` apply the rule: if the store data holds a remembered 1004 or 1002 and the outcome is an
      error of any kind, return that error as the outcome, mapped to a `BridgeError` with the host call's code and
      details. Make T025 pass.
- [x] T027 [P] [US2] Add to `host_call_tests.rs` first the recursion case (FR-024, acceptance 2.7): a component that calls
      `host.call("extension_backend_call", ...)` receives 8000, and no second invocation starts (assert that `compiled_count()` stays at one; T033 adds
      the same check for the scheduler's `accepted()`). See it fail, then it passes with T022 already in place;
      if it does not, fix `call_as_backend`.
- [x] T028 [P] [US2] Write `src-tauri/src/extensions/backend/log_tests.rs` first (FR-021): after a refused host call (8000
      from the list, 1002 from a denial), a timeout, a failed backend and a `busy`, the extension's log (read with
      `extension_logging_read`) holds one entry each with the class of the error and no internals. See it fail.
- [x] T029 [US2] Implement the log writes: in `backend/mod.rs` one function `log_failure(ctx, class, detail)` that writes
      through the extension log API (find the function behind `extension_logging_write` in `src-tauri/src/extensions/logs.rs`;
      if it needs a `CallContext` and params, build them; do not add a second logging path), called from `host_call.rs`
      for every refusal and from `backend::call` for every `InvocationError`. Make T028 pass.

**Checkpoint**: US1 and US2 together: a backend does only what its extension may, with the same dialog.

---

## Phase 5: User Story 3 - A broken or hostile backend cannot hurt the vault (Priority: P1)

**Goal**: every bound holds, concurrency is bounded with a short queue, update and removal cancel and drain, and one
backend's failure touches nobody else.

**Independent Test**: `cargo test --lib extensions::backend::{bounds,scheduler,gate}` and the isolation test; the vault's
runtime keeps serving while a `forever` component runs.

- [x] T030 [P] [US3] Write `src-tauri/src/extensions/backend/bounds_tests.rs` first with short `RunBounds` (wall clock 200 ms,
      memory 2 MiB, fuel 5 000 000): `forever()` ends with `Timeout` within wall clock plus 1 s and a second call on another
      thread meanwhile returns normally (3.1); a compute loop with the clock far away ends `OutOfCpu` (3.2); `grow()` ends
      `OutOfMemory`, and a following `echo` call works and the process memory of the test did not keep the 2 MiB
      (3.3, check `Store` drop by running 50 growth calls in a row without failing); `calls_host_in_loop` of a cheap
      method ends in `Timeout` or `OutOfCpu`, never hangs (the deadline check and the per-call fuel). See them fail.
- [x] T031 [US3] Make T030 pass: in `invoke.rs` and `host_call.rs` fix whatever the tests show (typical: the epoch deadline
      must be set to `ceil(remaining / EPOCH_TICK)` ticks from now, `set_epoch_deadline` is relative to the current epoch;
      a growth failure surfaces as a trap, not a result). No new file.
- [x] T032 [P] [US3] Write `src-tauri/src/extensions/backend/scheduler_tests.rs` first with `QueueBounds` of 2 running device-wide
      and 1 per extension, 3 waiting device-wide and 1 per extension: a call runs at once when a slot is free; a second call
      of the same extension waits and runs when the first ends; a third of the same extension while one waits fails at
      once with `Busy`; a queue of waiters of two extensions is served round-robin; a waiter whose deadline passes leaves the
      queue and gets `Busy` and frees its place; a burst of 40 calls from 3 extensions ends with every call a result or a
      typed error and none lost (SC-009), and the calls of extension A do not delay B beyond the device-wide bound. See it
      fail.
- [x] T033 [US3] Create `src-tauri/src/extensions/backend/scheduler.rs` as in research R5: `Mutex<State>` plus `Condvar`,
      `Scheduler::new(bounds: QueueBounds)` and `fn acquire(&self, extension: Uuid, deadline: Instant) -> Result<Slot, InvocationError>` (the
      returned `Slot` releases and wakes the next waiter on drop), a counter `accepted()` for tests, round-robin cursor over
      extensions with waiters. Put the scheduler in `BackendRuntime`. In `backend::call` (T019) acquire a slot after
      `source::load` and before `invoke::run`; the deadline passed on is the one computed at acceptance, so queue time is
      part of the wall clock (FR-018). Make T032 pass.
- [x] T034 [P] [US3] Write `src-tauri/src/extensions/backend/gate_tests.rs` first (research R8): `cancel_and_drain` while a
      `forever` call runs ends it with `Cancelled` within two ticks and returns after it ended; a waiting call (scheduler
      full) leaves the queue with `Cancelled`; a call that arrives while the write side is held waits and then runs against
      the state the closure set (a closure that swaps the stored component: the call sees the new one); `cancel_and_drain`
      with no call running returns at once; the cache entry of the extension is forgotten. See it fail.
- [x] T035 [US3] Create `src-tauri/src/extensions/backend/gate.rs`: per extension an `RwLock<()>` and `Arc<AtomicBool>` in a
      map in `BackendRuntime`; `fn enter(&self, ext) -> Entered` (read guard plus the flag, taken in `backend::call` before
      the scheduler); `fn cancel_and_drain<R>(&self, ext, apply: impl FnOnce() -> R) -> R` (set the flag, take the write
      side, run `apply`, forget the extension's cache entries, clear the flag). The epoch callback of `invoke.rs` traps
      `Cancelled` when the flag is set; the scheduler wait also leaves on the flag. Make T034 pass.
- [x] T036 [US3] Hook the gate into the lifecycle. The registry functions have no host, so call it from the command layer:
      in `src-tauri/src/extensions/commands/manage.rs` (remove, disable) and `commands/install.rs` (the update path that
      replaces an installed version) wrap the registry call in `host.backends().cancel_and_drain(extension_id, || ...)` (find
      the exact call sites with `grep -n "remove(\|set_enabled\|install(" src-tauri/src/extensions/commands/*.rs`). Tests
      in `src-tauri/src/extensions/backend/lifecycle_tests.rs`: removing an extension while a `forever` call runs ends the
      call with `Cancelled` and the extension is gone; an update replaces the component and the next call runs the new one
      (FR-020); disabling cancels too. Write the tests first.
- [x] T037 [P] [US3] Write the isolation test in `src-tauri/src/extensions/backend/isolation_tests.rs` first (SC-004, 3.4): two
      extensions; the first's component traps, loops until timeout, grows until refused and floods the scheduler in turn;
      after each the second extension's `echo` returns normally, and so does the first's next `echo`. See it fail, then pass
      (it should pass with the earlier tasks; if not, fix the leak it shows).

**Checkpoint**: the P1 stories hold. Everything above runs on fixtures; no bundle is built by a tool yet.

---

## Phase 6: User Story 4 - An extension author declares and ships the backend (Priority: P2)

**Goal**: install checks the block, the world and the component and refuses with a named reason; a changed component is
refused; a resource request is recorded and changes no limit.

**Independent Test**: `cargo test --lib extensions::backend::install_check` and `extensions::registry::install` (quickstart
2).

- [x] T038 [P] [US4] Write `src-tauri/src/extensions/backend/install_check_tests.rs` first: a valid decl with the echo
      component passes; bytes that are not a component give `backend_component_invalid` with the path; a component without
      `handle`, one that imports an unknown function and one that imports a `wasi:` interface (what a `wasm32-wasip2` build has)
      give the same; a `world` string the host does not list
      (`haex:backend@9.9.9`) gives `backend_world_unsupported` with the string and the component is not compiled (3.3 of
      US4); a decl with `resources` passes and returns the request unchanged. See it fail.
- [x] T039 [US4] Create `src-tauri/src/extensions/backend/install_check.rs` with `pub const SUPPORTED_WORLDS: &[&str] =
&["haex:backend@0.1.0"]` and `pub fn check(decl: &BackendDecl, component: &[u8], runtime: &BackendRuntime) ->
Result<(), BundleRejection>`; add the two kinds as constants of `BundleRejection`
      (`BACKEND_WORLD_UNSUPPORTED`, `BACKEND_COMPONENT_INVALID`) with constructors next to `forbidden_permission` in
      `src-tauri/src/extensions/bundle/mod.rs` (path in `path`). Compile through `prepare`, then `forget` the entry
      (install keeps nothing, research R4). Make T038 pass.
- [x] T040 [US4] Wire the check into install: in `src-tauri/src/extensions/registry/install.rs` (`install_preview` and
      `install`, where the manifest's permissions are already refused with `forbidden_permission`) read
      `manifest.backend`, take the component's bytes from the `VerifiedBundle` files, call `install_check::check`, and return
      the rejection. A bundle without a block must take exactly the old path (SC-006). Tests added to
      `registry/install_tests.rs` first: an extension with a valid backend installs and a call works; a bundle whose block
      names a missing file is refused by the format (kind `manifest_invalid` with the path; this case needs T046 (stage B) and the pin
      bump (T053), so mark the test `#[ignore = "needs haex-bundle with backend check, T053"]` and un-ignore it in T053); a bad
      component is refused with its kind; a bundle without a block installs and starts as before.
- [x] T041 [P] [US4] Add to `source_tests.rs` the signature case (acceptance 4.4, SC-007) at start and install: a bundle
      whose stored component blob was changed is refused by `verify_stored_bundle` (`SignatureFailed`) and by `load`
      (`Unverified`), for both a changed byte and a swapped file.
- [x] T042 [P] [US4] Add to `invoke_tests.rs` the resource-request case (acceptance 4.5, FR-015): an extension whose decl
      requests `wallClockMs` of 600 000 and `memoryMiB` of 4096 runs with `RunBounds::DEFAULT`: a `forever` component still
      ends at the default wall clock (use a `RunBounds` with a short wall clock) and `grow` still ends at the default memory.
      Implement nothing new if it passes; if `BackendResources` reaches `RunBounds` anywhere, remove that path.
- [x] T043 [P] [US4] Show the two new refusal kinds in the install dialog: find where the frontend maps
      `forbidden_permission` (`grep -rn "forbidden_permission" src/ i18n/ 2>/dev/null`), add `backend_world_unsupported` and
      `backend_component_invalid` with German and English texts in the same place and format, and add a case to the
      existing check script if the mapping has one.

---

## Phase 7: Stage B - `haex-space/vault-sdk` (own pull request, lands first)

**Goal**: the format, the tool and the client know the `backend` block and `backend.call`, so a real bundle can be signed
and a frame can call it. These tasks run in the vault-sdk repository, by its own workflow: its constitution asks for a
spec there, so T044 writes a short one.

**Independent Test**: the crate's tests and `vitest` in that repository; a bundle with a valid block verifies, each bad
block is refused with `manifest_invalid` and the path.

- [x] T044 [US4] In the vault-sdk checkout create a worktree
      (`git worktree add .worktrees/backend-block -b feat/backend-block --no-track origin/main`) and write the short spec
      there with `/speckit-specify` from `specs/110-wasm-extension-backend/contracts/manifest-backend.md` and the
      client part of `contracts/bridge-backend.md`; the stage A documents are the source, not to be copied wholesale.
- [x] T045 [P] [US4] In `crates/haex-bundle/src/backend.rs` write the tests first (`backend_tests.rs` or the crate's test
      layout) from the table of `contracts/manifest-backend.md`: a valid block passes; not an object, an unknown key in
      `backend` or in `resources`, a missing or non-string `component` or `world`, a component path that breaks the path rule
      or does not end `.wasm`, a component that is not a file of the bundle, a `world` that does not match
      `^haex:[a-z][a-z0-9-]*@\d+\.\d+\.\d+$`, a resource that is not a positive integer: each refused with
      `manifest_invalid` and the right path. See them fail.
- [x] T046 [US4] Implement `check_backend(backend: &JsonValue, files: &[SignedFile]) -> Result<(), String>` in
      `crates/haex-bundle/src/backend.rs` (the pattern of `openers.rs`, the error names the first broken rule) and call it
      from `assert_valid_manifest` in `crates/haex-bundle/src/verify.rs` next to `check_openers`. Add the module to
      `lib.rs`. Make T045 pass. Add one test vector of a valid bundle with a backend block to `test-vectors/`.
- [x] T047 [P] [US1] In `src/` (TypeScript) add `src/api/backend.ts`: `backend.call(operation: string, payload?: unknown):
Promise<unknown>` over the bridge method `extension_backend_call` with params `{operation, payload}`; a bridge error with
      `details.class` rejects with an error that carries `class`, `code` and `message`. Write the vitest first
      (`src/api/__tests__/backend.test.ts`): the right method and params; a `1004` answer repeats the call after
      `extension:permission-resolved` (reuse `permissionRetry.ts`, up to `MAX_PERMISSION_PROMPTS`); each class of the
      contract reaches the caller with its `class`; `payload` of 4 MiB or more is rejected before sending. Export it from the
      package entry like the other APIs.
- [x] T048 [P] [US4] Add the `backend` block to the TypeScript manifest type and to the manifest builder or validator the
      `haex` tool uses (find with `grep -rn "openers" src/ scripts/`), with tests: the block round-trips, unknown keys are
      refused.
- [x] T049 [P] [US4] Add `examples/backend-echo/`: a Rust crate for `wasm32-unknown-unknown`, turned into a component, that implements `handle` of
      `haex:backend@0.1.0` (the `wit` file copied from the contract, `wit-bindgen` for the bindings), the method names of
      the 13 methods, typed wrappers for the storage ones and `host.call` for the rest, an `echo`, a `parse` and a `count` operation, a manifest with the block, and a README with the
      author rule of the contract (requests that may prompt before the first write). Build it in CI if the repository builds
      examples; otherwise document the command.
- [x] T050 [P] [US4] Document in the vault-sdk docs (where manifests are described) the `backend` block, the world version
      rule of research R3, and the author rule; add the CHANGELOG entry through a conventional commit
      (`feat(bundle): backend block in the manifest`, `feat(client): backend.call`).
- [x] T051 [US4] Run the repository's gates (crate tests, `vitest`, typecheck, prettier, the example build), open the pull
      request, merge it with rebase-merge, and let the release workflow publish. Record the **full merge commit SHA** in
      the pull request of stage A and in `specs/110-wasm-extension-backend/research.md` R10.
- [x] T052 [US4] Verify that the three vault-sdk crates share one pin in haex-vault (`haex-bundle`, `haex-autofill`,
      `haex-passgen`, `src-tauri/Cargo.toml` lines near 227-233): they must be bumped together.

---

## Phase 8: Integration of stages A and B

- [x] T053 Bump the pin of `haex-bundle`, `haex-autofill` and `haex-passgen` in `src-tauri/Cargo.toml` to the SHA of T051
      (update the comment above them), run `cargo update -p haex-bundle` and the two others, build, run
      `cargo test --lib extensions::`, and un-ignore the test of T040. Fix any break the three crates' updates cause, and
      only those.
- [x] T054 Add `src-tauri/src/extensions/backend/bundle_roundtrip_tests.rs`: build a real bundle with the crate's builder (find
      the helper the install tests use to sign a bundle), put the echo component and a manifest with a `backend` block in
      it, install it, call it through the bridge, and check every refusal of the table in
      `contracts/manifest-backend.md` end to end (each bad block refused by the format, bad world and bad component by
      haex-vault). Write it first; it passes once T053 is in.

---

## Phase 9: Polish and cross-cutting (stage C)

- [x] T055 Measure and tune on desktop (research R4 and R5): with a 1 MB and a 5 MB real component compiled from the
      example of T049, record compile time and per-call instantiate time; with the `forever` and a
      compute fixture set `RunBounds::DEFAULT.fuel` so it is of the order of the wall clock. Write the numbers into `research.md`
      R4 and R5, change `limits.rs`, and update the table of R5. If a trivial call exceeds 5 ms over the bridge round trip
      once compiled, find out why before moving on. Android part done 2026-12-24 on a Pixel 11 (research R4): 1.16 MB
      compiles in about 1.0 s and 4.93 MB in about 3.85 s, no remedy needed. Repeat calls grow with the size (22–64 ms),
      likely from the read and hash of the stored component on every call at that time; not profiled (R4).
- [x] T056 Android (SC-008, research R11): build the vault for Android with the feature, install the bundle of T049, run quickstart
      step 1 and the lifecycle actions from step 4 that the example supports on-device, and record the result and APK-size
      estimate in `research.md` R11 and in the plan's performance line. Done 2026-12-23 on a Pixel 11: the example has no
      shell, file watch or slow variant, so step 4a/4b need the variants of T057. APK size: the spike's 3.95 MB estimate
      remains; it was not remeasured in a release APK.
- [x] T057 Rig scene on desktop: find where spec 108's end-to-end scene lives (T018 of `specs/108-extension-host-tokens/tasks.md`)
      and add a scene that follows quickstart §4: install the test bundle, call twice, a `forever` variant ends with `timeout`,
      the foreign-table variant opens the dialog and the repeat after the answer works, removal during a call ends with
      `cancelled`.
      **Done 2026-12-24 (scene `extension-backend`, fixture `backend-test`): steps 1 to 5** (install, two calls without memory,
      unknown operation, a call that waits ends with `timeout`, a pure loop ends with `out_of_cpu` or `timeout`, the foreign-table
      dialog names the extension, a denial ends with `permission_denied`, the repeat after the answer works). **Step 6 moves to
      §4b** (an update or removal during a call asks first since the amendment); it is still open with the steps below.
      **Done 2026-12-24, part 2 (scenes `extension-backend-close` and `extension-backend-change`): T094's steps as far as a
      rig can drive them.** §4a: closing the last tab with a shell and a folder watch asks once and names the extension and
      what runs; "end" ends both, "keep" lists both and ending from the list works, "stay" changes nothing; an extension
      without a backend closes without a question. §4b: disabling while a call runs, answered with "cancel" (the call runs on
      to its own end), "end now" (disabled before the call would have ended, the call ends with `cancelled`) and "wait"
      (disabled only after it ended); removing while a call runs, answered with "end now". The frame is gone after a
      disable, so the scene reads how the call ended from the extension's log (a removal deletes that log). The close scene does not run on Android
      (no folder watching there).
      Found while writing them: a backend could not get a shell permission, because the question named the program as the
      extension wrote it and not its canonical path (`BridgeError.asks` is never serialized, so the backend path lost it);
      fixed in `backend/host_call.rs` and `invoke.rs`, tested in `host_call_asks_tests.rs`.
      **Done 2026-12-25, part 3.** `extension-backend-host`: step 7, a granted `extension_web_fetch` from a backend runs and a
      denied one ends with `permission_denied`; step 8, a question answered after the wall-clock limit still returns its
      answer. The rig cannot drive a system file picker, so the scene uses `extension_dialog_confirm`, which stops the clock
      the same way; the picker itself is covered by `user_wait_tests.rs` only. `extension-backend-lock`: step 9, a shell, a
      folder watch and a running call end when the vault is locked. `extension-backend-update`: §4b step 3, an update from
      the marketplace while a call runs, answered with "cancel" and "wait" ("end now" is covered for disable and removal).
      `extension-backend-change` also removes with "cancel" and "wait"; `extension-backend-close` reloads the page after
      "stay" (no question, nothing ends).
- [x] T058 [P] Add the terms to `CONTEXT.md` in the form it already uses for extension terms (look at how `haextension`,
      `bridge` and `grant` are written): Backend, Invocation, the world, the device pool is not yet a term.
- [x] T059 [P] Fill in the checkboxes of `specs/110-wasm-extension-backend/checklists/requirements.md` that the finished work
      settles, and check each FR and SC of `spec.md` against a test or a rig step; list any that has none in the pull request.
- [x] T060 Run the gates once from the worktree: `nix develop --command pnpm exec prettier --check` on the touched files, the Rust tests of
      `extensions::` in the memory-limited scope, `nix develop --command scripts/with-nix-gl.sh cargo clippy --manifest-path src-tauri/Cargo.toml --lib -j 1` for the new
      module (do not fix unrelated warnings), `nix develop --command pnpm typecheck`, and every `pnpm check:*` (also through `nix develop --command`) that the install-dialog change
      touches. Put the exact commands and results in the pull request description.
- [x] T061 Open pull request A (feature branch to `main`, rebase-merge), then, after merge, delete the worktree
      (`git worktree remove .worktrees/110-wasm-backend`) and tick this file.

---

## Phase 10: Follow-ups, not in this phase

- [x] T062 Open an issue or note for each deferred item so it is not lost: the dev-mode path for a backend from a local file
      (research R6), per-device limits and the device pool (design, phase 2), the resource part of the permission dialog,
      background triggers and agent tools without a window (phase 3), device interfaces (USB, serial, PC/SC), a compiled-code
      cache with an integrity tag if T055 shows compile time is a problem, and a model job that goes on without a frame and
      hands its result to the backend through a completion trigger (research R15, "Why not keep model jobs"). Done
      2026-12-27: dev-mode path #1621, limits, device pool and permission dialog #1622, background triggers and agent tools
      #1623, device interfaces #1624, model jobs without a frame #1625. No issue for the compiled-code cache: T055 found
      that no remedy is needed for components up to a few MB (research R4).

---

## Phase 11: Amendment of 2026-12-12 - parity, bounded host calls, end at close (PR P)

**Goal**: a backend may call every method the frame may (FR-009, FR-010, FR-025), every host call is bounded by the
invocation's clock, cancel flag and the frame (FR-026), a call that waits for the user stops the clock (FR-028), and the
close of the vault ends invocations and what they started (FR-027). The design is research R6 and R12 to R14.

**Where**: haex-vault, `src-tauri/`. Work in the worktree `.worktrees/spec-110-backend-parity` (the repository's commit
hook refuses commits in the primary checkout). Tests are written first and seen to fail; Rust tests live in
`*_tests.rs` next to the module. Before a task authors a new named function, struct or module, consult the graph
(`graphify query "<intent>"`). Run cargo as the header of this file says.

**Independent Test**: `cargo test --lib extensions::backend extensions::bridge::backend_methods vault_gate`, then
quickstart "Parity and bounded host calls" and steps 7 to 9 of section 4.

### Foundation

- [x] T063 Inventory, read only: list every non-test site in `src-tauri/src/extensions/` and `src-tauri/src/passwords/` that
      waits (`block_on(`, `recv_timeout`, `.recv()`, `wait_timeout`, `thread::sleep`, `blocking_pick`, `blocking_save`),
      map each to its bridge method (use `bridge/allowlist.rs` and `allowlist/*.rs`), and record in `research.md` R12 a table:
      method, kind (`inline`; `short local`, awaited to its end even after a cancel; `long`, meaning outside party or user, abandoned at
      a cancel or the deadline; see R12 step 3), its own bound. The kinds `inline` are exactly the database,
      key-value, log and context methods and `extension_permissions_check_database` (the other permission checks go through the
      runner); a method with a wait and no bound is listed as a finding and
      gets a bound in T071. This table is the input of T070 and T071.
- [x] T064 [P] Write `src-tauri/src/extensions/backend/clock_tests.rs` first: an `InvocationClock` built from a deadline
      reports `deadline()` and `remaining()`; `extend(by)` moves the deadline forward by exactly `by` and every clone of
      the `Arc` sees it; `expired()` is false before and true after; reads from two threads while a third extends never
      see a deadline earlier than before (monotonic). Register in `backend/mod.rs`. See it fail.
- [x] T065 Create `src-tauri/src/extensions/backend/clock.rs` (`InvocationClock`, an atomic count of nanoseconds since an
      anchor `Instant`; `new(deadline)`, `deadline()`, `remaining()`, `expired()`, `extend(Duration)`). Replace the plain
      `Instant` deadline by `Arc<InvocationClock>` in `backend/caller.rs`, the epoch callback and the checks in
      `backend/invoke.rs`, `host_call` in `backend/runtime.rs`, the scheduler wait and outer deadline in
      `backend/mod.rs` and `backend/scheduler.rs`, and `CallContext.backend_deadline` in `bridge/dispatch.rs`
      (`Option<Arc<InvocationClock>>`; the readers in `bridge/database.rs` call `.deadline()`, `bridge/permissions.rs` only
      tests `is_some()`). The test constructors that say `backend_deadline: None` keep compiling. Make T064 pass and
      `cargo test --lib extensions::backend extensions::bridge::database` stay green.

### User Story 2 - parity (spec FR-009, FR-010, FR-025)

- [x] T066 [P] [US2] Rewrite `src-tauri/src/extensions/bridge/backend_methods_tests.rs` first: `NOT_FOR_BACKENDS` equals
      `["extension_backend_call"]` (hard-code the one name, so growing the list changes the test); every name in it exists in
      `METHODS`; for every name of `METHODS`, `backend_allows(name)` (a pure function, no handler runs) is true unless the
      name is in the list; `call_as_backend` answers `NotSupported` for `extension_backend_call` and for an invented name. See
      it fail.
- [x] T067 [US2] In `src-tauri/src/extensions/bridge/backend_methods.rs` replace `BACKEND_METHODS` by
      `pub static NOT_FOR_BACKENDS: &[&str] = &["extension_backend_call"]` and rewrite the module comment to say parity,
      with the checklist for the author of a new method from `contracts/bridge-backend.md` §2. Add
      `pub fn backend_allows(method: &str) -> bool`. In `bridge/dispatch.rs::call_as_backend` refuse a name for which it is
      false with `BridgeError::not_supported()` and run every other name through `call`. Update the doc comment. Make
      T066 pass. Do not merge before T071 (a method that blocks would be unbounded).
- [x] T068 [P] [US2] Update `src-tauri/src/extensions/backend/host_call_tests.rs` first: the cases that expected 8000 for
      `extension_filesystem_read_file`, a shell method and `extension_dialog_confirm` now expect the same outcome the frame
      path gives (compare the error code, or the result, of `dispatch::call` and of the component for the same request);
      keep the core-table, foreign-table, forged-identity and recursion cases; add the per-method table of
      `contracts/bridge-backend.md` §3 for every method except `extension_backend_call`. Run the same request through
      both paths, using fixtures or controlled substitutes for external boundaries such as network, shell, mail, peers,
      files and dialogs; do not rely on T066's name-level `backend_allows` check for outcome parity. A method whose
      outcome legitimately differs because the permission prompt is raised after the invocation (R7) is compared by
      code only. Keep the valid frame recursion call (it starts its requested invocation) separate from the backend
      refusal assertion (8000). See the changed cases fail before T067 and pass after it.
- [x] T069 [P] [US2] Add to `host_call_tests.rs` the grant cases (acceptance 2.1a, 2.3): a component whose extension holds a
      grant to read a file in a temp folder reads it through `extension_filesystem_read_file` and gets the frame's bytes; the
      same component without the grant ends with the 1004 of the frame and the open question in `host.permissions`; a
      component that calls `extension_web_fetch` for an address with no grant gets the frame's 1004. Use the grant helpers
      of `fs/test_support.rs` and `web_tests.rs`.

### User Story 3 - bounded host calls, user waits, end at close (spec FR-026 to FR-028, FR-027)

- [x] T070 [P] [US3] Write `src-tauri/src/extensions/backend/host_runner_tests.rs` first (the runner takes the method
      function as a parameter so a test can pass a stalled one): `INLINE` equals exactly the list of T063 (hard-coded);
      an inline method runs on the calling thread and a non-inline one on another; a stalled method ends the invocation
      with the `timeout` class within 1 s of the clock's deadline while the worker runs to its own bound (SC-011); setting
      the cancel flag ends the wait with `cancelled` within 50 ms and cooperatively releases the worker's tracked context
      before the drain window expires; closing the frame session ends it with `cancelled` (FR-029); the worker's late
      result is dropped and does not reach the next call; a method inside `user_wait` does not end at the clock's deadline,
      the guard records its full duration even if the wait begins and ends between runner polls, the clock is moved forward
      by the accumulated wait duration before checking it, and the answer is returned (acceptance 10); a wait past
      `RunBounds.user_wait` (shortened in the test) ends with `timeout` (acceptance 11); cancelling
      a short local fixture that is running when a disable starts is awaited, its write lands before the change applies and
      the next call is refused with `cancelled`; a long fixture is abandoned at the cancel, and if it registers a resource
      afterwards the registry's `end_all` runs again; a worker releases its tracked context before it reports completion; a
      cancel during a user wait ends it at once. See it fail.
- [x] T071 [US3] Create `src-tauri/src/extensions/backend/host_runner.rs` (`HostRunner`, `INLINE`, the worker on
      `tauri::async_runtime::spawn_blocking` with a clone of the `CallContext`, the 10 ms poll of research R12). In
      `bridge/blocking.rs` add `WaitScope` (a thread-local holding the cancel flag and the `user_waiting` flag) and
      `pub fn user_wait<R>(work: impl FnOnce() -> R) -> R`, a no-op outside a scope; the guard records each wait's elapsed
      duration when it ends, and the runner adds accumulated durations to the deadline before checking it. Add
      `user_wait: Duration` (300 s) to `RunBounds` in `backend/limits.rs`. Route `SessionBridge::call` in
      `backend/host_call.rs` through `HostRunner`.
      The runner waits for `short local` methods to finish even after a cancel
      or the deadline, and abandons `long` ones; a `long` worker that finishes after the extension's change re-runs the
      registry's `end_all` for that extension. For every method T063 listed without a bound, add one in that method's own file (if T063 finds more than a handful,
      split this into its own PR before the rest). Make T070 pass.
- [x] T072 [P] [US3] Add tests first for the three dialogs of haex-vault, in their own `*_tests.rs` (`bridge/dispatch_tests.rs`
      for `extension_dialog_confirm`; the test files next to `remote_storage_dialog.rs` and `encrypted_folder_choose.rs`): a
      dialog open inside a backend invocation ends at once, with its pending entry resolved and the event that withdraws it
      emitted, when the invocation's cancel flag is set; and still ends on the frame's end and on its own 300 s bound as
      before. Add: a component that calls `extension_dialog_confirm` after its frame closed gets a typed error and no
      dialog event is emitted (FR-010). See it fail.
- [x] T073 [US3] In `bridge/methods.rs` (`dialog_confirm`), `remote_storage_dialog.rs` (`Dialog::answer`) and
      `encrypted_folder_choose.rs` replace the single `recv_timeout(300 s)` by a short `recv_timeout` loop inside
      `blocking::user_wait` that also ends on the scope's cancel flag, keeping the existing withdrawal code that runs after
      the wait. Behaviour outside a backend is unchanged. Make T072 pass and the existing dialog tests stay green.
- [x] T074 [US3] In `fs/dialogs.rs` run the calls of the native `Dialogs` implementation (`blocking_save_file`,
      `blocking_pick_folder`, `blocking_pick_files`, `blocking_pick_file`) inside `blocking::user_wait`. Add a test in
      `fs/dialogs_tests.rs` with a fake `Dialogs` that never answers: through a backend the call ends at the shortened
      user-wait bound with `timeout`, and a late answer from the fake does not change the result of the next call. Say in
      the module comment that the operating system's picker is not withdrawn.
- [x] T075 [P] [US3] Write first `backend/close_tests.rs` (SC-010, FR-027): with a test `VaultGate`, an invocation blocked in a
      cancellation-aware worker, and a shell session, a file watch and a model job each started by a component, run
      `gate.request_close()` plus `drain_with` (shortened windows) and assert `DrainOutcome::Drained`, that the invocation
      ended with `cancelled`, the worker released its cloned `CallContext` and tracked `VaultDb` within the drain window,
      and the shell, watch and job are gone (use the registries' counts:
      `host.shells`, `host.fs.watches`, `JobRegistry`). Add to `backend/gate_tests.rs`: after `cancel_all` a new `enter`
      is refused with `Cancelled`. See them fail.
- [x] T076 [US3] In `backend/gate.rs` add `Gate::cancel_all()` (sets every extension's cancel flag, sets a `closed` flag that
      makes `enter` return `Cancelled`, never cleared). Put the hook in one
      function `backend::cancel_on_close(token, backend_gate)` that awaits `token.cancelled()` and calls `cancel_all()`;
      `src-tauri/src/app_setup.rs` (near the media server start) spawns it on the vault gate, and T075 calls the same
      function with its test gate. Make T075's gate case pass.
- [x] T077 [US3] Make the rest of T075 pass: whatever a backend starts must end at the close. Read where each ends today
      (`registry/lifecycle.rs` lines 159-163 `end_all` / `close_all`, the `ChildRegistry` for shell processes, the model job
      registry's `cancel_all`); if the close does not reach a kind (file watch, peer lobby, mail watch, model job), add the
      end to the close path at the smallest place that already owns that kind, and record in `research.md` R14 which kind
      needed it. Do not add a second owner.

### Documents, checks, delivery

- [x] T078 [P] Correct `docs/plans/2026-12-04-wasm-backend-design.md` line 73 ("not allowlisted for backends") with a pointer to
      the amendment (research R6, ADR-0030). Update `specs/110-wasm-extension-backend/checklists/requirements.md` for
      FR-025 to FR-032, SC-010 to SC-012,
      and check each FR and SC changed by the amendment against a test or a rig step; list any that has none in the PR.
- [x] T079 [P] Add the author checklist of `contracts/bridge-backend.md` §2 to the doc comments of `bridge/allowlist.rs` (one
      comment above `CORE`) so an author adding a bridge method meets it. Open an issue in `haex-space/vault-sdk` for the
      template and docs: the author rule now matters for every method, and a backend can call all of them.
- [x] T080 Add the rig steps of `quickstart.md` §4 steps 7 to 9 to the scene of T057 (if T057 has not landed, add them to
      its task description instead and tick them there): a granted `extension_web_fetch`, a picker answered late, and a
      shell plus a watch ended by locking the vault.
- [x] T081 Run the gates once from the worktree as T060 does for the touched files (prettier, the Rust tests of `extensions::`
      and `vault_gate` in the memory-limited scope, clippy for the touched modules without fixing unrelated warnings,
      `pnpm typecheck`). Put the exact commands and results in the PR description.
- [x] T082 Open pull request P (`spec-110-backend-bridge-parity` to `main`, rebase-merge, Conventional Commits, no tool
      attribution), then after merge remove the worktree (`git worktree remove .worktrees/spec-110-backend-parity`) and tick
      this file.

---

## Phase 12: Closing the last frame asks what to do with what still runs (PR Q, US5)

**Goal**: for an extension with a backend and running activity, closing its last tab asks the user to end it, keep it, or
stay; kept activity runs without a frame, is listed, and the user ends it from there; a running invocation always ends with
`cancelled` when its frame closes (FR-029 to FR-032, research R15).

**Where**: `src-tauri/` and the frontend (`src/`). Frontend commands run through the devShell (`nix develop --command pnpm ...`).
**Independent Test**: `cargo test --lib extensions::background extensions::commands::frames`, `pnpm vitest run` for the files of
T091 and T093, then quickstart 4a.

- [x] T083 [US5] Inventory, read only: for shells (`extensions/shell/`), file watches (`extensions/fs/watch.rs`), peer lobbies
      (`extensions/peers/`), mail watches (`extensions/mail/watch.rs`) and model jobs (`model_jobs/state.rs`), record in
      `research.md` R15 a table: how items are listed, how one item and all items of the extension are ended, whether the item
      can run without a frame (what happens to its output or events), and whether it changes state in a way that needs an event.
      It checks that the kinds FR-030 settles (shell, file watch, peer lobby and mail watch kept; model job always ended) can run without a frame as assumed, and is the input of T085. A kind that cannot is reported to the operator before T085.
- [x] T084 [P] [US5] Write `src-tauri/src/extensions/background_tests.rs` first: `background_activity(extension_id)` lists a started
      shell, ordinary and chooser-authorized file watches, a peer lobby, a mail watch and a model job (fakes from the existing
      test supports) with kind, id, start time and `keepable`; chooser-authorized file watches and model jobs are not keepable;
      ending one removes it; the change event is emitted on start and on end with `hasBackend`; an extension
      without activity gives an empty list. Register in `extensions/mod.rs`. See it fail.
- [x] T085 [US5] Create `src-tauri/src/extensions/background.rs`: `Activity`, `ExtensionHost::background_activity`, and the emit of
      `extension-background-activity` from the places where each registry starts and ends an item (the smallest hook each
      registry already has; no second owner). Make T084 pass.
- [x] T086 [P] [US5] Write `src-tauri/src/extensions/commands/frames_close_tests.rs` first (`extension_frame_close`): `keep: false`
      ends everything as today; `keep: true` on the last frame of an extension with a backend leaves the keepable kinds
      running and ends the model jobs of the frame; `keep: true` with another frame still open changes nothing; chooser-
      authorized file watches end with their frame and are never kept; model jobs end with their frame and do not trigger the
      question by themselves; an extension without a backend ignores `keep`; reload (`extension_frame_reloaded`) asks
      nothing and ends nothing. See it fail.
- [x] T087 [US5] Cancel an invocation when its frame closes (FR-029): in `backend/invoke.rs` the epoch callback also checks
      `ctx.session.is_open()` (one atomic read) and traps `Cancelled`; `host_runner.rs` already leaves its wait on a closed
      frame and now answers `cancelled`. Test in `invoke_tests.rs`: a looping component whose frame closes ends with
      `cancelled` within a tick, with another frame of the extension still open. Write the test first.
- [x] T088 [US5] In `commands/frames.rs` add `keep: Option<bool>` to `extension_frame_close` and apply R15 step 2; regenerate the
      ts-rs bindings the repository commits (`src/types/bindings/`, only the files this change touches). Make T086 pass.
- [x] T089 [P] [US5] Write `src-tauri/src/extensions/commands/background_tests.rs` first: `extension_background_activity_list`
      returns the items of all extensions with the extension's name; `extension_background_activity_end` ends one item, a kind
      or all of an extension, is idempotent, and refuses an unknown extension id with the repository's usual error. See it fail.
- [x] T090 [US5] Implement both commands in `commands/` and register them in the invoke handler (`lib.rs`); they need a vault
      session, so they are not in `APP_SCOPED_COMMANDS`. Make T089 pass.
- [x] T091 [P] [US5] Write the vitest cases first for `src/composables/useExtensionFrame.ts` (next to its existing tests): register
      the activity event listener before loading `extension_background_activity_list`; reconcile the loaded snapshot with
      events received while it loads so an activity start before listener registration cannot be missed and a stale snapshot
      cannot overwrite a newer event. The close guard is registered only while the current activity says the extension has
      a backend and keepable activity; the guard's
      `choices` are end and keep; confirming with keep calls `extension_frame_close` with `keep: true`, with end with
      `false`; reload does not run the guard; the existing unsaved-changes guard (`closeGuard` effect) still works and the two
      are combined into the one guard the tab holds (a tab has a single guard slot).
      _Done differently:_ the repository has no vitest; the pure parts (`src/lib/extensions/backgroundActivity.ts`: tracker,
      reconciliation, the guard's result and choices) are tested by `scripts/check-extensions-background.ts` (`pnpm
check:extensions`). The tab's guard is registered once at mount (`useExtensionCloseGuard.ts`) and decides when the tab
      closes whether to ask, so it needs no re-registration when the activity changes.
- [x] T092 [US5] Frontend: add optional `choices` to `CloseGuardResult` (`src/lib/wm/types.ts`), render them in
      `src/components/wm/CloseConfirm.vue` through `useWmCloseConfirm.ts` (a guard without `choices` renders as today), listen to
      the event in `useExtensionFrame.ts`, combine both guards into one, pass `keep` in `closeAsync`, and add the texts to
      `src/i18n/locales/en.json` and `de.json` next to `extensions.frame.closeGuard` (the question names the extension and
      the kinds and number of items). Make T091 pass.
- [x] T093 [US5] The background activity view: a store `src/stores/extensionBackgroundActivity.ts` (list command plus event), a
      component that lists items with kind, extension and start time and ends one or all, placed where the repository
      keeps vault-wide extension settings (find it with `graphify query "extension permissions settings view"`), texts in
      both locale files. Vitest first for the store (list, event update, end). _Done as_ the node check of T091; the store
      only wires the tracker to the command and the event.
- [x] T098 [P] [US6] Write first in `src-tauri/src/extensions/backend/gate_tests.rs`: `change(extension, End, f)` keeps today's
      behaviour (flag set, running calls end with `cancelled`, `f` runs after); `change(extension, Wait, f)` refuses new
      `enter` calls with `cancelled`, lets a running fixture invocation finish with its own result, and runs `f` only after
      it; `escalate` during a wait sets the flag and the invocation ends with `cancelled`; a wait is finite (a fixture that
      runs to the wall clock ends with `timeout` and `f` then runs). See it fail.
- [x] T099 [US6] In `backend/gate.rs` add `ChangeMode { End, Wait }`, make `cancel_and_drain` take it (callers in
      `extensions/host.rs::backend_change` and the registry hooks pass `End` unless a mode is given), and add `escalate`.
      Make T098 pass.
- [x] T100 [P] [US6] Write first in `src-tauri/src/extensions/commands/running_work_tests.rs`: `extension_running_work` reports
      running invocations, a waiting dialog and the kept activity of R15, and zeros when idle; `extension_set_enabled`,
      `extension_remove` and `extension_install` (update) with `running: "wait"` apply after the call finished and return its
      result to the frame, with `"end"` or no value at once; `extension_change_escalate` ends a waiting change. See it fail.
- [x] T101 [US6] Implement `extension_running_work` and `extension_change_escalate`, add `running` to the three commands in
      `commands/manage.rs` and `commands/install.rs`, register the new commands in `lib.rs`, and regenerate the ts-rs bindings
      this change touches. Make T100 pass.
- [x] T102 [P] [US6] Write the vitest cases first for `src/components/settings/extensions/ExtensionManageView.vue`,
      `src/components/extensions/RemoveDialog.vue` and the install dialog: each asks (wait, end now, cancel) only when
      `extension_running_work` says something runs, names the kept activity that ends too, passes `running` on, keeps the
      dialog open while a change waits and offers "end now", and asks nothing when idle. _Done as_
      `scripts/check-extensions-running-change.ts` over `src/lib/extensions/runningChange.ts` (asks only when a call runs,
      passes the answer on, cancel changes nothing, names what ends along); the three components are wired to it and are not
      covered by a component test, the repository has none. Kept activity alone does not ask: it ends with the change as before.
- [x] T103 [US6] Implement the frontend of T102 with one shared dialog component and the texts in `src/i18n/locales/en.json` and
      `de.json`. Make T102 pass.
- [x] T094 [US5] Rig scene: add quickstart 4a and 4b to the scene of T057 (or to its description if T057 has not landed).
- [x] T095 [P] Update `checklists/requirements.md` for FR-029 to FR-033 and SC-012 and SC-013; add the term "background activity" to `CONTEXT.md`;
      note in the contract that kept items are not taken over by a new frame.
- [x] T096 Gates as T081, plus `pnpm vitest run` for the touched files, `nix develop --command pnpm typecheck`, and every
      `pnpm check:*` the frontend change touches (i18n key checks included). Done: the repository has no vitest, the node
      check scripts took its place (`pnpm check:extensions`, 117 tests), and `typecheck`, `typecheck:scripts`, `lint` and
      `format:check` pass.
- [x] T097 Open pull request Q (merge commit: the repository allows no rebase or squash), then remove the worktree and tick
      this file. Merged as #1455 on 2026-12-19; the review found that the app never wired the background events (fixed
      before the merge).

Left open by PR Q, as follow-ups of its review (the first two are done in the follow-up PR after it):

- [x] Closing one of several frames of an extension no longer offers End and Keep. A close guard is told which tabs close
      together (`CloseContext`: one tab, a window, a workspace), and the extension's guard asks only when no other tab of the
      extension stays open. Tests: `scripts/check-wm-guards.ts`, `check-extensions-background.ts`, `check-extensions-apps.ts`.
- [x] "End now" during the preparation of an install, disable or remove (before the change enters the gate) is no longer
      lost: the dialog repeats the escalation until the change is over (`escalateUntilSettled`). The gate keeps no early
      click, so no click can end a later change. Tests: `check-extensions-running-change.ts` and two in `gate_tests.rs`
      (an early click is not kept; a late click never leaves the cancel flag set).
- Not verified in the running app: the dialogs over the install drawer, and the rig scene of quickstart 4a and 4b (T094 added
  it, nobody ran it).

---

## Dependencies and order

- **T001** first (docs). **T003** (spike) before **T004** onward; its result can stop the phase.
- **Phase 2** blocks everything after it. Inside it: T006 → T007; T008 → T009 → T010 → T011; T012 → T013; the three chains
  are independent after T005.
- **US1** needs Phase 2. **US2** needs US1's `invoke.rs` (T018) and `backend::call` (T019). **US3** needs US1; the scheduler and
  the gate need `backend::call`. **US4's** Rust part (T038-T043) needs only Phase 2 and T016, so it can run in parallel with
  US2 and US3.
- **Stage B (T044-T052)** is independent of stage A's Rust and is the critical path for T053. Start it as soon as T003 passes.
- **T053** needs T051. **T054** needs T053. **Phase 9** needs everything before it.
- **Phase 11 (PR P)** needs the merged PR A. T063 first (it sets `INLINE`). T064 → T065 (the clock is used by T071). T066 →
  T067 → T068/T069 are independent of the runner and can land first (parity alone is already testable, but the bounds
  must follow before it ships: do not release T067 without T071, because a method that blocks would then be unbounded).
  T070 → T071 → T072 → T073 → T074. T075 → T076 → T077 (T077 may find work in several registries).
  T078 to T082 last. **Phase 12 (PR Q)** needs P (the per-frame cancel of T087 uses the runner). T083 first; T084 → T085;
  T086 → T088 (after T087); T089 → T090; T091 → T092 → T093 (the frontend needs the commands and the event of T085, T088
  and T090); T098 → T099 and T100 → T101 (T099 first, T101 needs T099), T102 → T103 (the frontend needs T101);
  these come after T088 and T090 and before T096. T094 to T097 last.

## Parallel examples

- After T013: T014, T015 and T016 in parallel (three test files and a manifest reader), then T017 → T018 → T019.
- During US2/US3: T021 + T023 + T028 (tests) in parallel; T030 + T032 + T034 (tests) in parallel; the implementations
  follow their tests.
- Stage B: T045, T047, T048 and T049 in parallel once T044 is done.
- Phase 12: T084, T086, T089 and T091 are test tasks in different files and can be written in parallel.
- Phase 11: T064, T066, T070, T072 and T075 are test tasks in different files and can be written in parallel; T068 and T069
  follow T067; T078 and T079 are independent of the code.

## Implementation strategy

**MVP = US1 + US2 on fixtures** (T001-T029, with T003 first). That is the smallest slice that is both useful and safe: a
call that works and a backend that has no extra right. Do not ship US1 without US2: a backend with a stub host function
is harmless, but the first real extension needs the host function and its rights together.

Then US3 (bounds, queue, gate), which makes the feature acceptable to ship, then US4 and stage B, which make it usable by
a real author, then stage C (tuning, Android, rig). Land stage B first and bump the pin once; do not publish a bundle that
the format cannot sign.

**Frame close (Phase 12, PR Q).** After P. The smallest slice is T083-T088 (the host ends or keeps and an invocation of the
closing frame is cancelled), which is testable without UI; the question and the list (T091-T093) follow.

**Amendment (Phase 11).** Parity without bounds is unsafe to ship, so the order is the clock (T063-T065), the runner
(T070-T071), user-wait handling (T072-T074), then parity on (T066-T069) and the close (T075-T077). The smallest
shippable slice includes T063-T074 and T066-T069 together; do not release parity before user-wait handling, because a
dialog answered after the invocation deadline must return its answer (FR-028). Release them in one PR.

**Checkpoints.** After T003: go or stop on Android. After T029: show the operator a frame calling a fixture through the real
bridge with a prompt and a refusal. After T037: run the whole bypass and bound corpus. After T054: a real signed bundle runs
end to end.
