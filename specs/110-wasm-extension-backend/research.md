# Research: An extension can ship a backend (WebAssembly, phase 1)

Each entry: the decision, why, what else was weighed. Facts that come from reading the code are marked as such; numbers
that are starting values and not measurements say so.

## R1. Runtime: wasmtime 51, synchronous API, minimal features

**Decision.** `wasmtime` 51 with `default-features = false` and features `runtime`, `cranelift`, `component-model`,
`std`. The synchronous API, because every bridge handler is a blocking function run by `spawn_blocking`
(`bridge/dispatch.rs`, `commands/frames.rs:238`); the guest's `host.call` is then a plain function that calls
`dispatch::call`. Dev-only: the `wat` feature, so test components are text.

**Why.** It is the runtime of the component model with fuel, epoch interruption and a resource limiter, which are the
three bounds FR-014 needs. Measured on 2026-12-04 (x86_64 Linux, empty program, `opt-level = "z"`, LTO, stripped): 5.7 MB
with the compiler. The runtime-only build (0.57 MB) is not an option, because it can only load precompiled native
code and the design rules that out.

**Alternatives.**

- Wasmer: a second large dependency with a different limit model; no gain here.
- wasm3 / wasmi (interpreters): no component model; the interface would be hand-made and the speed too low for the
  compute use case.
- The async API: it would let a call wait for a prompt without a thread, but R7 makes waiting unnecessary, and async
  would turn the whole host-call path async for no other benefit.

**Trust.** wasmtime is the one new piece of trusted code on the path. The ADR (ADR-0030) names it; task T004 runs
`cargo audit` (or the repository's equivalent) and keeps the dependency pinned in `Cargo.lock`.

## R2. How each bound is enforced

| Bound (FR-014)       | Mechanism                                                                                                                                                                                                               | Error class              |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ |
| CPU                  | fuel: `Config::consume_fuel`, `Store::set_fuel(limit)`; out of fuel traps                                                                                                                                               | `out_of_cpu`             |
| Wall clock           | epoch interruption: one ticker thread increments the engine epoch every 10 ms; the store's deadline is `ceil(limit / 10 ms)` ticks. Queue time is part of the limit, so the deadline is fixed when the call is accepted | `timeout`                |
| Memory               | `Store::limiter` with `StoreLimits` (memory bytes, tables, one instance); a refused growth traps                                                                                                                        | `out_of_memory`          |
| Host calls in a loop | each `host.call` checks the deadline and the cancel flag on return, and counts against the fuel (the import itself costs a fixed amount)                                                                                | `timeout` / `out_of_cpu` |

**Gap found by reading the design against the API.** Epoch interruption fires only while guest code runs, not while
the guest waits inside a host call (a slow query). The deadline check after every `host.call` closes that for the case
where the call returns, but a host call that itself blocks (a network request, a mail server, a dialog) is outside it.
Phase 1 with a short method list could leave that to the methods' own limits; with every method open to a backend
(FR-009) it cannot, so R12 to R14 add a runner that bounds each host call by the invocation's clock, the cancel flag
and the vault's close.

**Cancellation** (R8) uses the same epoch callback: `Store::epoch_deadline_callback` returns a trap when the gate's
cancel flag is set, so a cancel lands within one tick.

**Why a ticker thread, not a timer per call.** One 10 ms thread for the process is cheap, has no allocation per call
and is how wasmtime documents epoch use. 10 ms is also the resolution of SC-002 (end within 1 s of the limit has two
orders of magnitude of slack).

## R3. The interface (world) and its version

**Decision.** One WIT package `haex:backend@0.1.0` with the world below (the file is `contracts/backend-world.wit`).
Payloads cross as JSON text in a `string`, as in the bridge, so the interface needs no per-method typing and a new host
method never changes it.

```wit
package haex:backend@0.1.0;

interface host {
  /// One host method of the bridge, by name, with its parameters as JSON. The error is the
  /// bridge error as JSON: {"code": 1004, "message": "...", "details": {...}}.
  call: func(method: string, params: string) -> result<string, string>;
}

world backend {
  import host;
  /// The invocation as JSON: {"kind":"call","name":"...","payload":...}. The result is JSON.
  export handle: func(invocation: string) -> result<string, string>;
}
```

**Versioning rule.** The manifest names the world (`"world": "haex:backend@0.1.0"`). The host keeps a list of worlds it
supports and compares the whole string. While the major version is 0, a different minor version is a different world
(0.x gives no compatibility promise). A world the host does not list is refused at install with the version named
(US4 scenario 3). A component that names the right world but does not fit it (a missing export, a wrong type) is a
separate refusal (R4).

**What authors build (measured 2026-12-04 with the example backend of vault-sdk spec 002).** A backend built for
`wasm32-wasip2` imports twelve `wasi:` interfaces (`wasi:cli/stdout`, `.../environment`, `.../exit`, `wasi:io/streams`, ...)
from the standard library's runtime support, whether or not it uses them, and none of them is in this world, so install
refuses it. A module built for `wasm32-unknown-unknown` and turned into a component (`wasm-tools component new`, which the
`wit-bindgen` bindings prepare) imports only `haex:backend/host@0.1.0` and exports `handle`; it ran against a linker that
provides that one import. So the supported build is `wasm32-unknown-unknown` plus that step. Providing a sandboxed WASI
(no preopens, no network) would let `wasip2` builds in, at the cost of a dependency and a larger surface; it is not part of
this phase.

**Why a single `handle` with a `kind`.** The later phases add `tool`, `event` and `timer` as new kinds of the same
export (design, "Invocation model"); the component keeps one entry point and branches on `kind`. Phase 1 sends only
`call`.

**Alternatives.** Typed WIT functions per capability (`db`, `kv`, `log`): better bindings, but a second copy of the
bridge surface to keep in step; the design chose the generic import for the first version and lets the vault-sdk
wrap it in typed functions.

## R4. Compiling and keeping the component

**Decision.**

- At **install**, compile the component, link it against the world and call `instantiate_pre`. That one step checks
  that it is a valid component, that its imports are all provided by the world, and that `handle` exists with the right
  type. The result is thrown away; install does not keep compiled code.
- At the **first call after a process start**, read the component with `read_verified_file_within(q, bundle_id,
path, MAX_COMPONENT_BYTES)` (it re-hashes the stored bytes against the signed list: FR-004 "before every start"),
  compile it, build an `InstancePre` and keep it in a map in memory keyed by the component's SHA-256. A later call finds
  it there by the hash the signed list gives for the component and does not read or hash the stored bytes again: the
  entry was made from bytes that matched that hash, so what runs is the verified code even if the stored blob changed
  since; the change is refused when the entry is made again (a process start, or an update, a disable or a removal
  through the gate, R8). An update gives a new hash, so the old entry is simply never asked for again.
- **No on-disk cache** of compiled code in this phase. `Component::deserialize` is `unsafe` because a tampered file is
  native code; avoiding it keeps the sandbox claim simple (the only native code the process runs is what the compiler
  made from bytes that were just verified). If the compile time is a problem on the Android vault, a cache with an
  integrity tag is its own decision then.

**Measured in T055 (2026-12-23, desktop; Android is measured in T056).** Real components built from the `backend-echo`
example with heavy dependencies added (release, `wasm32-unknown-unknown`, `wasm-tools component new`): 1.16 MB with `regex`
and `pulldown-cmark`; 4.93 MB with `syntect`, `image` (twelve codecs) and `chrono-tz` as well, at `opt-level=3`. Host: the
test build with `wasmtime` and `cranelift` at `opt-level=3`, so close to a release host.

| Component    | Size    | Compile | Instantiate and one call |
| ------------ | ------- | ------- | ------------------------ |
| echo fixture | 661 B   | 2.2 ms  | 34 µs                    |
| real         | 1.16 MB | 1.40 s  | 56 µs                    |
| real         | 4.93 MB | 5.22 s  | 61 µs                    |

Compile time grows with the size, about 1.1 s per MB on this machine; the call does not (it is instantiation, not
compilation, as the goal in the plan assumes). **The compile counts against the first call's wall clock.** `run_call`
starts the clock, then `source::load` compiles the component and nothing can interrupt it; if the clock has run out by
then, `run_for_frame` answers `timeout`. The compiled component stays in the cache, so the repeat of that call is fast.
This happens once per component and process start, and only when compile time plus the call exceeds the wall clock:
10 s is about 9 MB on this machine. The remedies, none chosen (the phone numbers below say none is needed at these
sizes): compile outside the call's clock under a bound of its own, compile when the extension starts, or the cache with
an integrity tag below.

**Measured on a phone (2026-12-24, T055).** A Pixel 11 (Android 17), the same two components, the app built as a debug
build with `wasmtime` and `cranelift` at `opt-level=3` (as for the desktop table; `main`'s dev profile does not set it,
a release build compiles them at Cargo's default of 3). The page calls `echo` three times through the frame and times
each call, so the numbers include the bridge round trip. The first call after a process start includes the compile:

| Component | Size    | First call (compile) | Repeat calls |
| --------- | ------- | -------------------- | ------------ |
| real      | 1.16 MB | 1002 ms (one run)    | 22 ms, 39 ms |
| real      | 4.93 MB | 3869 ms, 3839 ms     | 61–64 ms     |

The 4.93 MB figures are two cold runs, the second after an app restart; the 1.16 MB figure is a single run. Through
the two sizes that is about 0.76 s per MB plus roughly 0.1 s fixed, so the 10 s wall clock is reached near 13 MB. The
phone compiled faster than the desktop of the table above (about 1.06 s per MB), so the earlier guess that a phone
needs a remedy from about 3 MB was wrong; **no remedy is needed for components up to a few MB**. A build without the
`opt-level=3` setting is far slower: the debug app of T056 took 1035 ms for the 75 KB example.

The repeat calls grow with the size of the component (22–39 ms at 1.16 MB, 61–64 ms at 4.93 MB), while the desktop
table puts instantiate and one call at 56–61 µs. [Likely] the difference is the read and the new hash of the stored
bytes that `source::load` did on every call when this was measured, which the desktop measurement leaves out; it was not
profiled. With that load the goal "a trivial call adds under 5 ms once compiled" did not hold on the phone for a
component of several MB.

**Why not compile once and share across extensions.** Each extension has its own component; a shared `Engine` is enough.

## R5. Limits as constants, and the scheduler

**Existing code evaluated** (graph query on 2026-12-04, graph rebuilt at `630ada726`; spaex fragment
`graphify-first-authoring`). The operator chose option A on 2026-12-04: constants now, shaped like the existing pattern.

- `registry/limits.rs`, `ExtensionLimits` (`max_rows`, `max_concurrent`, `max_sql_bytes`, `timeout_ms`,
  `max_response_bytes`): the table `extension_limits`, which the user changes per extension in the settings and the bridge
  reads (`sql::exec::limits_of`). **Phase 2 extends this** with the backend's values (wall clock first) and adds the
  device scoping of ADR-0001 there, instead of new tables. Phase 1 does not touch it.
- `model_jobs/limits.rs`: constants as upper bounds ("an extension may stay below them, never above"), with the user's
  per-extension duration in `ExtensionLimits.model_job_timeout_ms`. **`backend/limits.rs` follows this pattern.**
- `browser_bridge/runtime.rs` `Limits` and `sql::exec::Limits`: other structs of that name for other bounds. The backend's
  structs are `RunBounds` and `QueueBounds`, so there is no third `Limits`; the pair of existing types is the stored `ExtensionLimits` (settings form, `u32`, `MIN`/`MAX`) and the read form `sql::exec::Limits` (`u64`, `limits_of`), and the model jobs added their field to both. Phase 2 does the same for the backend.
- `extensions/host.rs` (running SQL calls per extension, `max_concurrent`): counts SQL calls; the backend scheduler
  counts invocations and queues them, a different contract. Not reused.
- `model_jobs/local_slot.rs`: lends the chat's one local model and waits for a running turn. A one-at-a-time slot, not a
  bounded queue per extension. Not reused.

**Decision.** One file, `backend/limits.rs`, with two small structs that bundle the values that belong together, each
with a `DEFAULT` associated constant: `RunBounds` (wall clock, memory, fuel, fuel per host call, payload, result,
component size: what one call may use) and `QueueBounds` (running and waiting counts, device-wide and per extension).
These are the starting values. They are chosen by reasoning, not measured, and T055 tunes them with the fixtures (the
loop fixture sets the fuel against the wall clock).

| Limit                                        | Value                                                                      |
| -------------------------------------------- | -------------------------------------------------------------------------- |
| Wall clock per invocation, queue time incl.  | 10 s                                                                       |
| Memory per invocation                        | 64 MiB                                                                     |
| Fuel per invocation                          | 10 000 000 000 (about the order of work of 10 s of compute; tuned in T055) |
| Running at once, device-wide / per extension | 4 / 2                                                                      |
| Waiting, device-wide / per extension         | 32 / 4                                                                     |
| Payload / result                             | 4 MiB each                                                                 |
| Component file                               | 25 MiB (the bundle's entry limit, `haex-bundle` `ENTRY_BYTES`)             |

A manifest's resource request is validated and ignored for the limit (FR-015): the effective value is the constant.

**Measured (T055, 2026-12-05; the numbers behind the table).** `extensions/backend/measure_tests.rs`, run with
`--ignored --nocapture`:

- **Fuel against the clock.** A tight loop of the `forever` fixture burned 2 000 000 000 fuel in 1.42 s, about
  1.4 billion fuel per second. 10 000 000 000 fuel therefore ends an empty loop after about 7 s, the order of the 10 s wall
  clock; code that works on memory burns fuel more slowly per second, so the wall clock ends such a call first and the fuel
  is the backstop for tight compute. The default stays as chosen.
- **Per call.** Instantiating and calling a component once took 122 µs for the 661-byte fixture and 193 µs for the 75 KB
  `backend-echo` of the vault-sdk, both over 1000 calls on one compiled component. The bridge round trip stays far
  under the 5 ms of the task.
- **Compile.** The 75 KB component compiled in 1.25 s and the 661-byte fixture in 14.5 ms, **on a debug build of the host**
  (the dev profile builds wasmtime without optimization), so these are an upper bound. The same component and the five
  calls of the spike on a release build for Android (research R11) took 0.20 s in all.
- **Real 1 MB and 5 MB components (T055, 2026-12-23).** Instantiating and calling took 56 µs and 61 µs; compiling took
  1.40 s and 5.22 s (table in R4). The fuel stays at 10 000 000 000: the rate of 1.4 billion per second means about 7 s
  for an empty loop, the order of the wall clock, and no number here argues for another value. `limits.rs` is unchanged.
- **Which bound a never-ending call meets first (rig scene `extension-backend`, 2026-12-24).** A loop of pure
  computation burns the fuel in about 7 s on a desktop and ends with `out_of_cpu` before the 10 s wall clock; a slower
  device ends it with `timeout`. A loop of cheap host calls (the context) ends with `out_of_cpu` too: 10 000 fuel a call
  allows a million of them. Only a loop whose calls take time (a storage read, a database round trip) is always stopped by
  the wall clock with `timeout`. SC-002 and its first scenario now say so: a backend that waits on the host ends with `timeout`, and for
  pure computation the class is whichever bound comes first. The scene asserts exactly that.

**Scheduler.** A `Mutex<State>` and a `Condvar`. `State` holds the running count, per-extension running and waiting
counts, and a queue of waiters grouped by extension. A call that finds a free slot runs at once. Otherwise it joins its
extension's queue if the device and per-extension waiting bounds allow (else `busy` at once) and waits on the condvar
with the call's deadline. A freed slot goes to the next extension in round-robin order that has a waiter and a free
per-extension slot. A waiter whose deadline passes leaves the queue and fails with `busy`. The waiting thread is a
`spawn_blocking` thread; with at most 32 waiters that is well inside tokio's blocking pool.

**Alternatives.** `tokio::sync::Semaphore`: it would need `block_on` from a blocking thread and gives no round-robin by
extension. A queue per extension in a `Vec<VecDeque>` is what `State` is, without the extra layer.

## R6. Dispatch: a backend may call what the frame may call (amended 2026-12-12)

**Decision.** `dispatch.rs` gets `call_as_backend(ctx, method, params)`: the session must be open; a method in
`NOT_FOR_BACKENDS` answers `NotSupported` (8000), exactly as an unknown method does; every other method runs
`call(ctx, method, params)`, the function the frame uses, with the **same** `CallContext`. `bridge/backend_methods.rs`
holds `NOT_FOR_BACKENDS: &[&str] = &["extension_backend_call"]` and nothing else (FR-009, FR-024).

**Why the same `CallContext`.** `CallContext.session` is the frame session of the frame that made the call, and
`session.extension_id` is the only source of identity in the whole bridge (read from the code). A host import that
captures the context needs no new identity logic, so FR-013 holds by construction, and `is_enabled` and the permission
checks run on every call without a second implementation. Methods that show something or act on the frame (dialogs,
header, tab attention, events) act on that session's frame, which is what FR-010 asks for.

**Tests (FR-025, SC-003).**

1. `NOT_FOR_BACKENDS` equals `["extension_backend_call"]` exactly, and every name in it exists in `METHODS`. Growing the
   list needs this test to change, which a reviewer sees.
2. For every name of `METHODS` not in the list, `call_as_backend` does not answer `NotSupported`. A method added to the
   allowlist is in the backend's reach without a second edit; the test proves it.
3. The bypass corpus, once through the frame and once through a fixture component, gives the same outcomes, and a
   per-method table run gives the same outcome for the frame and the backend for the same request.

**Supersedes.** The first version of this decision was an opt-in list of thirteen methods (database, key-value, log,
context), chosen so that a backend could never reach a method that needs a window, outlives the call or returns
secrets. The operator withdrew it on 2026-12-12: a backend is the extension's extended arm, so it gets what the
extension gets, no more and no less. The earlier reasons do not disappear; they become the work of R12 to R14: waits
bounded, resources owned by the extension and ended at close.

**On the default.** An opt-in list was the safe default for "code the vault owner did not write". With parity the code is
the extension's own, behind the permission model it already lives under, and the rule "never more than the frame" is
the one that protects the vault. A method that must not reach a backend is a one-line, reviewed entry in
`NOT_FOR_BACKENDS` with a test change, and the author of a new bridge method is asked, in the contract's checklist, to
say how it behaves when called twice in a row from a clean state (R7's repeat).

**Alternatives.** A `backend: bool` on every `Method`: a 500-line mechanical diff, and it brings back a second list.
Keeping the opt-in list and growing it by request: the operator's rule "not less" fails for every method not yet added.

**Development frames (amended 2026-12-27, issue #1621).** A frame that shows a development server
(`FrameSource::DevServer`) has no stored bundle. Its component is the file `public/<backend.component>` of the project
folder (`backend/dev_source.rs`): `public/` is the folder that Vite and Nuxt serve at the root and copy to the root of the
bundle. The file and the manifest are read on every call, so a rebuilt component runs without an install; it is compiled
again only when its bytes changed. The file is unsigned, so there is nothing to verify, but only a registered development
version reaches it, and only while developer mode is on. Limits, permission checks and host calls are those of an installed
backend. In the first version a call from such a frame answered `no_backend`. Still different from an installed extension:
closing the last development frame ends its background activity without the question of R15.

## R7. Permission prompts without waiting (reading of FR-012 and FR-023)

**Finding (read from the code and the SDK).** A bridge call that needs a permission does not wait for the user. The
handler returns `1004`, `dispatch::call` shows the prompt (`permissions::ask`, once per identical open question), and
the frame's SDK waits for `extension:permission-resolved` and **repeats the call** (`vault-sdk/src/client/
permissionRetry.ts`, at most 8 prompts per call).

**Decision.** A backend follows the same protocol, one level out:

1. The guest's `host.call` goes through `dispatch::call`, which raises the prompt and returns the `1004` error to the
   guest as the JSON error string.
2. The host remembers the **first** `1004` or `1002` that a `host.call` returned during the invocation.
3. If the invocation ends with an error (whatever the guest returned, and whichever bound it ran into after the
   refusal), the frame receives that remembered error, not the guest's. If it ends with a result, the frame receives the
   result. The one error that goes ahead of the remembered one is `cancelled`: the extension changed, and the frame's
   repeat would meet the new state anyway. A bound that ended the call after a refusal does not: a guest that retries a
   refused call until its fuel is gone would otherwise show the caller `out_of_cpu` and hide the permission it lacks. The
   caller repeats after the answer, and a bound that is real shows itself in that run.
4. The SDK sees `1004`, waits for the answer and repeats `backend.call`. The repeat is a **new invocation** from a clean
   state. If the user allowed, the request passes now; if the user denied, the next `host.call` returns `1002`, and the
   invocation ends with that, which the frame receives as `permission_denied`.

**What this means for the spec.** FR-012's behaviour is met: the same dialog, in the name of the extension, once per
open question, and the answer decides. FR-023 is met by construction: nothing waits for a person, so no limit runs
during the wait, and a closed frame leaves nothing to withdraw beyond what `PERMISSION_REQUEST_CANCELLED` already does
for a frame. The first wording of FR-023 ("an invocation waits") described a design this plan does not use; the operator
agreed on 2026-12-04 and FR-023 now says that an invocation never waits for the answer, that the caller repeats the
call after it, and that no limit runs for the time the user takes.

**Consequence for authors (goes into the contract and the SDK docs).** The repeat runs the whole backend again. A
backend that writes and then asks for a permission would write twice. The rule for authors: make every request that may
prompt **before** the first write, or make the writes idempotent. The corpus test includes a fixture that violates the
rule, to show the repeat.

**Alternative (rejected): block inside `host.call`.** It would need a way to wait for an answer (the permission state
has `ask_with_context` and a resolve event, no wait), a thread held for as long as a person takes, and a rule that stops
the clock. More code, a longer-held thread, and no better result for the frame.

## R8. Update, disable and removal: the gate

**Existing code evaluated.** `model_jobs/state.rs`, `JobRegistry`: in-memory records of running model jobs with
`cancel_all` and `cancel_owned_by(owner)`. It is keyed by job and owner and holds what a model job needs to cancel and to
enforce its limits. It cancels but does not drain, and it has no read/write gate that holds a change back until the last
call ended, which FR-020 needs. Evaluated, not reused; the gate follows its rule of in-memory state with no persistence.

**Decision.** `backend/gate.rs`: per extension an `RwLock<()>` plus an `AtomicBool` cancel flag. An invocation (running
or waiting in the scheduler) holds the **read** side from the moment it is accepted. Update, disable and removal call
`gate.cancel_and_drain(extension_id)`: it sets the flag (running guests trap at the next epoch tick, waiting ones leave
the queue; both end with `cancelled`), then takes the **write** side, which returns when no invocation holds the read
side. It applies the change, drops the extension's compiled-component entries, clears the flag and releases. A call that
arrives while the write side is held blocks on the read side and runs against the new state, or against none (then
`no_backend`).

**Where it is called (read from the code).** `registry/remove.rs::remove`, the update path in `registry/install.rs`, and
the disable path in `registry/lifecycle.rs`. T-tasks name the exact lines when they open those files.

**Why a lock and not a counter.** The write side gives "after all of them" without extra code, and the std lock is
already how the rest of `ExtensionHost` guards state (`host.rs`).

## R9. Error classes on the bridge

The SDK reads `{code, message, details?}`. The existing codes keep their meaning; the class names of FR-017 travel in
`details.class`, so a caller can tell `timeout` from `busy` without new codes the SDK does not know. Two new codes cover
what no existing code fits.

| Class (FR-017)            | Code                     | `details.class`                      |
| ------------------------- | ------------------------ | ------------------------------------ |
| no backend                | 8001 NotAvailable        | `no_backend`                         |
| timeout                   | 7000 LimitExceeded       | `timeout`                            |
| out of CPU                | 7000 LimitExceeded       | `out_of_cpu`                         |
| out of memory             | 7000 LimitExceeded       | `out_of_memory`                      |
| result too large          | 7000 LimitExceeded       | `result_too_large`                   |
| busy                      | 7000 LimitExceeded       | `busy`                               |
| permission denied         | 1002 (pass-through)      | `permission_denied`                  |
| prompt required           | 1004 (pass-through)      | as the host call gave it             |
| invalid payload or result | 3001 Validation          | `invalid_payload` / `invalid_result` |
| backend failure           | 3100 BackendFailed (new) | `backend_failure`                    |
| cancelled                 | 3101 Cancelled (new)     | `cancelled`                          |

`1004` is not an error class of the spec's list; it is the signal that makes the SDK repeat the call (R7) and is listed
here so the mapping is complete. The message of every error is generic: it never names a table, a file or another
extension (FR-062 of spec 017 stays true).

## R10. Where the manifest block is checked: two places

**Finding (read from the code).** `haex-bundle` (in the vault-sdk repository, used by the `haex` tool in a WebAssembly
build and by haex-vault) checks every manifest block in `verify.rs::assert_valid_manifest`; `tools` and `openers` have
their own modules (`tools.rs`, `openers.rs`) as the pattern. The check does **not** reject unknown top-level fields; the
blocks it knows are strict inside. haex-vault's `Manifest` only reads fields it uses and treats wrong-typed optional
fields as absent.

**Decision.**

- The **shape** of `backend` is checked in a new `haex-bundle/src/backend.rs`, called from `assert_valid_manifest`:
  `component` (a bundle path by the existing path rule, ending `.wasm`, and a file of the bundle), `world` (the pattern
  `^haex:[a-z][a-z0-9-]*@\d+\.\d+\.\d+$`), `resources` (an object whose known keys `wallClockMs`, `memoryMiB`, `fuel`
  are positive integers, other keys refused). Unknown keys in the block are refused (FR-002). Because the shape check is
  in `haex-bundle`, the `haex` tool refuses a bad block at sign time and haex-vault at install, with one implementation.
- Whether the **component is valid** and **fits the world** is checked only in haex-vault (R4), because `haex-bundle`
  also builds to WebAssembly for the `haex` tool and must not depend on wasmtime. The tool may later run a lighter
  check with a parser crate; not in this phase.
- The **world list** (which versions are supported) is the host's business, as the opener kinds are
  (`openers.rs` module comment), so `haex-bundle` checks only the pattern.

**Recorded.** "Validated and recorded" (FR-015) is met by the stored manifest: it is part of the signed bundle, and
`Manifest.backend` reads it from there. No table, no copy.

**Order.** The SDK change lands and is released first; haex-vault bumps `haex-bundle` (and the other two vault-sdk
crates, which share one pin) to that merge commit. Until then the haex-vault branch builds against a local override that
is never committed (constitution IV and II).

**Landed (2026-12-04).** Stage B is merged in `haex-space/vault-sdk` (pull request #128, rebase-merge). The merge
commit, and the commit the pin of T053 names, is `7e2ea0cb3b4677b165e446d1d052da8c397f4065`. The release pull request
(6.4.0) is still open; the pin is by commit, so it does not wait for it.

## R11. Android, and the fallback

**Risk.** The whole phase assumes Cranelift can generate and run code in the Android vault's process (an anonymous
executable mapping, the same kind a browser engine uses). [Likely] it works for `aarch64-linux-android`; it is not
verified here, and the size on that target is not measured.

**Decision.** T003 is a spike: build the minimal wasmtime program for `aarch64-linux-android` with the repository's
toolchain, run a component with the loop and echo fixtures on a device, and record the binary size added and the time
to compile and instantiate. If the compiler does not run, the fallback is wasmtime's Pulley interpreter (a portable
bytecode target; slower, no executable memory). Whether Pulley is acceptable for the compute use case is then the
operator's decision, and SC-008 is revised before more is built. The spike result goes into this file.

**Spike result (2026-12-05, T003, done: go).**

- Built: the wasmtime 51 program (`runtime`, `cranelift`, `component-model`, `std`, `opt-level = "z"`, LTO, stripped)
  cross-compiles for `aarch64-linux-android` with the NDK of the repository's SDK (29.0.14033849, clang for API 26, the
  app's `minSdk`). The minimal binary is 4.22 MB; an empty Rust program built the same way is 0.27 MB, so the compiler
  adds about 3.95 MB (the x86_64 Linux figure of the design, 5.7 MB, is larger).
- Run: on a Pixel 11 (Android 17, SDK 37, aarch64) the Cranelift compiler runs. The spike loaded the `backend-echo`
  component of vault-sdk (`wasm32-unknown-unknown`, 75 KB), compiled it, instantiated it once per invocation through
  an `InstancePre`, answered `echo` and `parse`, passed `host.call` through to a host function, and returned the host's
  error to the guest; five invocations including compile took 0.20 s wall clock for the whole process. Pulley is not
  needed.
- Limit of the test: it ran as the `adb shell` user from `/data/local/tmp`, not inside an app's SELinux domain. The
  memory the compiler needs is anonymous memory made executable with `mprotect`, the same thing ART's JIT and WebView do
  in an app, so a refusal is not expected, but it stays to be seen in the app (T055 covers the Android run with the
  real runtime). Epoch interruption and fuel were not part of this spike: they are runtime behaviour, not platform.
- Decision: go. SC-008 stands as written; T004 onward may proceed.

**Device result (2026-12-23, T056, in the app).** The vault built for `aarch64-linux-android` with the runtime in it
(a debug build, `tauri android build --debug`, installed under a separate application id next to the release app) starts
on a Pixel 11 (Android 17) with no crash, so the Cranelift compiler also runs inside the app's own SELinux domain. The
`backend-echo` bundle (a signed `.xt`, 109 kB, component 75 KB) was picked from the file picker; the install preview
accepted it (the component compiles at install), the install ran, and an update of the same extension to a newer version
(same key) was offered as "Update from 0.1.0 to 0.1.1" and applied. The page then called the backend:

| Call              | Result                                                    | Time (debug build)            |
| ----------------- | --------------------------------------------------------- | ----------------------------- |
| `echo`            | `{"a":1}` back                                            | 1035 ms (first call: compile) |
| `parse`           | `{"chars":18,"lines":2,"words":4}`                        | 24 ms                         |
| `count` x3        | `{"calls":1}`, `{"calls":2}`, `{"calls":3}`               | 31, 38, 31 ms                 |
| unknown operation | error 3100, `class: backend_failure`, "unknown operation" | 27 ms                         |

The counter advances across calls because the example keeps it in the extension's storage; the component itself keeps
nothing between calls. SC-008's "the same bundle runs there without a second build" holds for this bundle.

Lifecycle on the device, with the example (which has no shell, file watch or slow variant, so nothing was running): the
update ran with the frame open; disabling asked nothing and closed the frame; enabling again and calling gave the same
results, and the counter had kept its value (storage survives a disable and an update); removing asked only whether to
keep the data and, with "delete data", the extension was gone and no question about background activity came. The
questions of quickstart 4a and 4b (a running shell or file watch, a call in flight) need the variants of T057 and were
not exercised here.

Size added to the APK: not measured in the app build (a debug build of 354 MB says nothing, and the delta would need a
release build with and without the runtime). The spike's figure of about 3.95 MB stays the number; the operator judged
it negligible for the app, so no further measurement is planned.

Compile time of a 1.16 MB and a 4.93 MB component on the device (T055, 2026-12-24): 1002 ms and about 3.85 s, see R4.
Not measured: a release build. The times above are a debug build and include the page's own message round trip.

## R12. Bounding every host call: the runner (FR-026)

**Finding (read from the code).** Bridge handlers are plain blocking functions. Their waits come from a few places
only: `bridge/blocking.rs::block_on` (about 60 call sites: web fetch, mail, peers, passwords, contacts, remote storage),
`recv_timeout` on a channel in three dialogs (`bridge/methods.rs` `dialog_confirm`, `remote_storage_dialog.rs`,
`encrypted_folder_choose.rs`, each 300 s and each ended by the frame's end), the native pickers in `fs/dialogs.rs`
(`blocking_pick_file` and friends), and local I/O. Only `database.rs` knows the invocation's deadline
(`CallContext.backend_deadline`). `block_on` returns the future's own output, so it cannot return "interrupted" without
changing every call site.

**Decision.** A `HostRunner` in `backend/host_runner.rs`, used by `SessionBridge::call`:

1. **Inline methods** run on the invocation's thread as today: the database, key-value, log and context methods, which
   are local and bounded (the database already honours the deadline). The list is `INLINE` in the same file, pinned by a
   test. Everything not in it is **not inline**, so a new method is bounded by default.
2. **Every other method** runs on a worker (`tauri::async_runtime::spawn_blocking`, the pool the frame's bridge calls
   already use) with a clone of the `CallContext`. The invocation's thread waits on the result in 10 ms steps (one
   epoch tick) and leaves the wait when the clock's deadline has passed, the cancel flag is set, or the frame session is
   closed. It then answers the guest with a typed error (`timeout` or `cancelled`), and `host_call` traps as it does
   after any call that ends past the deadline.
3. **Two kinds of non-inline methods** (the inventory of T063 assigns each method to one).
   - _Short local_: a local operation that is bounded by its nature (files, passwords, contacts, shell creation, and the
     like). The runner waits for the worker to finish **even after** the cancel flag is set or the deadline has passed. An
     update, disable or removal waits for the invocation, so a write that was already in flight lands before the change
     applies and none follows: the extension is first closed to new work (the cancel flag, refused at the runner's
     entry) and the running short operations are brought to their end. No handler needs a check of its own.
   - _Long_: it waits on an outside party or the user (network, mail, peer handshakes, model, dialogs, pickers). The
     worker is **not killed**: a blocking thread cannot be. It runs to the end of its own bound (the ones read so far are
     `MAIL_TIMEOUT`, `INVITE_DIAL_LIMIT`, the 300 s of the dialogs and the shell's stall limit, and T063 checks the rest),
     the runner leaves the wait at the deadline, the cancel flag or the frame's end, and the result is dropped. If such a
     worker registers something with the extension after the extension's change was applied (a peer lobby, a watch), its
     completion ends that again through the registry's `end_all`, so nothing of a disabled extension keeps running.
     A worker that holds a resource tracked by the vault's drain releases it before it reports completion; the vault close
     likewise waits for those.

**Inventory (T063, read from the code on 2026-12-16).** Every non-test wait site in `extensions/` and `passwords/` was
listed (`block_on(`, `recv_timeout`, `.recv()`, `wait_timeout`, `thread::sleep`, `blocking_pick`, `blocking_save`) and mapped
to the 104 methods of `bridge/allowlist.rs` and `allowlist/*.rs`. `extension_backend_call` stays out (R6), so 103 methods
are classified. A wait that is not in a bridge handler's own path does not make a method long: the shell's flow-control
wait (`shell/flow.rs`) runs in the output reader thread, the hangup grace (`shell/session.rs`) in a detached thread, and
`agent_tools`, `peers/{channel,watch}`, `sql/changes` and `registry/lifecycle` wait on change streams in their own tasks.

| Methods                                                                                                                                                                                                                                                               | Kind                                | Bound                                                                                                                                                                              |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `extension_database_query`, `_execute`, `_transaction`, `_register_migrations`; `extension_web_storage_get_item`, `_set_item`, `_remove_item`, `_clear`, `_keys`; `extension_logging_write`, `_read`; `extension_context_get`; `extension_permissions_check_database` | **inline**                          | the database honours the invocation's deadline; the others are one local read or write                                                                                             |
| `extension_get_info`, `extension_opener_take`, `extension_header_set`, `extension_tab_attention`, `extension_notifications_show`, `_dismiss`, `extension_permissions_check_filesystem`, `extension_permissions_check_web`                                             | short local (through the runner)    | none needed: a lock or one local read; no wait                                                                                                                                     |
| `extension_filesystem_read_file`, `_write_file`, `_read_dir`, `_mkdir`, `_remove`, `_exists`, `_stat`, `_rename`, `_copy`, `_known_paths`, `_open_stream`, `_close_stream`, `_watch`, `_unwatch`, `_is_watching`                                                      | short local                         | `read_file` stops at `max_response_bytes`; see finding 1 for `_copy` and `_remove` on a tree. `_watch` and `_open_stream` register a resource                                      |
| `extension_contacts_list`, `_read`, `_search`, `_photo`; `extension_password_list`, `_read`, `_create`, `_update`, `_delete`                                                                                                                                          | short local                         | `block_on` on the local database service; no timer, local only                                                                                                                     |
| `extension_shell_list_available`, `_create`, `_write`, `_ack`, `_resize`, `_close`                                                                                                                                                                                    | short local                         | none: `_create` starts a process and returns; `_close` never waits (`Session::end`). `_create` registers a resource                                                                |
| `extension_model_job_start`, `_cancel`, `extension_model_list`, `extension_model_access_request`, `extension_model_settings_open`                                                                                                                                     | short local                         | none: the handlers return at once; the job runs in its own task. `_job_start` registers a resource                                                                                 |
| `extension_peers_lobby_open`, `_lobby_close`, `_invite_cancel`, `_remove`, `_send`, `_close`, `_invite`                                                                                                                                                               | short local                         | `_invite` returns at once (`INVITE_DIAL_LIMIT`, 10 s, bounds the dial in its own task); the rest are local queue or table changes. `_lobby_open` and `_invite` register a resource |
| `extension_mail_build_rfc822`, `_stop_watch`, `_start_watch`                                                                                                                                                                                                          | short local                         | none: `_start_watch` spawns the watch and returns (its steps have `WATCH_OPERATION_TIMEOUT`, 60 s). `_start_watch` registers a resource                                            |
| `extension_mail_list_mailboxes`, `_fetch_envelopes`, `_fetch_message`, `_fetch_attachment`, `_set_flags`, `_move_messages`, `_search`, `_create_mailbox`, `_delete_mailbox`, `_rename_mailbox`, `_delete_messages`, `_append_message`, `_send_message`                | **long** (outside party)            | `MAIL_TIMEOUT`, 60 s (`mail/commands.rs::run`)                                                                                                                                     |
| `extension_web_fetch`                                                                                                                                                                                                                                                 | **long** (outside party)            | the extension's `timeout_ms` limit (`deadline(&limits)` in `web.rs`)                                                                                                               |
| `extension_web_open`                                                                                                                                                                                                                                                  | short local                         | hands the address to the operating system and returns                                                                                                                              |
| `extension_peers_join`                                                                                                                                                                                                                                                | **long** (outside party)            | `JOIN_LIMIT`, 15 s                                                                                                                                                                 |
| `extension_remote_storage_upload`, `_download`, `_list`, `_delete`; `extension_encrypted_folder_list`, `_download`, `_upload`, `_delete`                                                                                                                              | **long** (outside party)            | the extension's `timeout_ms` limit (`remote_storage.rs` `deadline(&limits)`; `encrypted_folder.rs::within`)                                                                        |
| `extension_remote_storage_list_backends`                                                                                                                                                                                                                              | short local                         | local read (`service.overview`)                                                                                                                                                    |
| `extension_remote_storage_add_backend`, `_update_backend`, `_remove_backend`, `_test_backend`                                                                                                                                                                         | **long** (user, then outside party) | the dialog `DIALOG_WAIT`, 300 s, then `RESOLVE_TIME` 10 s and the probe `TEST_TIME` 15 s (`CLEANUP_TIME` 5 s)                                                                      |
| `extension_dialog_confirm`; `extension_encrypted_folder_choose`                                                                                                                                                                                                       | **long** (user)                     | `DIALOG_WAIT` and `CHOOSE_WAIT`, 300 s each, ended by the frame's end                                                                                                              |
| `extension_filesystem_save_file`, `_save_files`, `_open_file`, `_show_image`, `_select_folder`, `_select_file`                                                                                                                                                        | **long** (user)                     | **none** in the handler (`blocking_save_file`, `blocking_pick_*`); see finding 2                                                                                                   |

**Findings of the inventory.**

1. `extension_filesystem_copy` and `_remove` walk a tree (`copy_tree`, `remove_dir_all`) with no time bound, and `_write_file`
   has a size limit but no time limit. They are local disk work and stay _short local_, so a change of the extension
   waits for them. A timer cannot stop a blocking walk. Whether a change of the extension may wait without a cap
   for a very large tree is open for T071 to decide with the operator; this inventory does not add one.
2. The six file pickers have no bound of their own. The runner gives them the user-wait bound of R13 (300 s) and drops a
   late answer; the picker stays on screen until the user closes it (a platform limit, FR-028).
3. The 13 mail methods, `web_fetch`, `peers_join` and the storage methods all have a bound. No other method waits
   without one.
4. Methods that register a resource with the extension (a watch, a stream, a shell, a job, a lobby, an invite, a mail
   watch) are the ones the `end_all` of step 3 must end when their worker finishes after a change.

**Why not change `block_on` and the handlers.** Racing a future inside `block_on` cannot produce the future's output on
interrupt, and passing the deadline into 60 call sites is a large diff for the same guarantee. The runner is one
file, reads no handler, and covers methods added later.

**Cost.** One thread hop per non-inline call (microseconds against calls that wait on the network or the user).
Effects completed before cancellation are not rolled back (an e-mail that was sent stays sent). A change of the
extension waits only for short local calls, which take milliseconds, and abandons long ones.

**Alternatives.** Run every call on a worker: simpler, but adds a hop to the database calls that make up most of the
traffic. Thread-local interrupt flag read by `block_on` and `recv_timeout`: cancels the worker early but needs the
signature change above; R13 uses it only where it is cheap (three channel waits).

## R13. Waiting for the user: the clock stands still (FR-028)

**Decision.** The invocation's deadline is a shared `InvocationClock` (`backend/clock.rs`: an `Arc` with an atomic
deadline), read by the epoch callback, `host_call`, the scheduler and `CallContext.backend_deadline` (which becomes
`Option<Arc<InvocationClock>>`; its readers call `clock.deadline()`). A call that waits for the user marks the worker's
scope with `user_waiting` through `blocking::user_wait(|| ...)` (a guard around the three channel waits and around the
`Dialogs` calls of `fs/dialogs.rs`). The runner sees the flag and, instead of comparing the clock, watches the wait's
own bound `RunBounds.user_wait` (300 s, the value the dialogs already use) and the cancel flag. The guard records the
duration when each wait ends; the runner adds all recorded durations to the deadline before checking it. Polling the
`user_waiting` flag alone is insufficient because a wait may begin and end between polls. Fuel is not touched: the guest
does not run while it waits.

**Withdrawal.** The three dialogs of haex-vault already end on the frame's end and resolve their pending entry after a
timeout. `blocking::user_wait` also lets them end on the invocation's cancel flag (a short `recv_timeout` loop reading
the scope), so an update, a disable, the frame's close and the vault's close withdraw the dialog at once and not after
300 s. The native picker of the operating system cannot be closed by the host: on a timeout or a cancel the call ends
with its typed error, the picker stays until the user closes it, and its answer is dropped. This is a limit of the
platform, written into FR-028.

**Slot.** A waiting invocation keeps its place among the running ones (FR-028), so a user who leaves a dialog open
holds one of the two slots of the extension for up to 300 s. The other slot and the queue (R5) stay available.

**Alternatives.** Count the wait against the clock: dialogs and pickers would fail with `timeout` in almost every
case, which is less than the frame can do. End the invocation with a prompt-like error and repeat after the answer:
needs the answer stored across invocations and re-shown dialogs; rejected.

## R14. The end of the vault session (FR-027)

**Finding (read from the code).** One process serves one vault session and a close ends the process
(`vault_gate/mod.rs`). `request_close` fires the gate's token; the drain waits for tracked work, including every live
`VaultDb`, for the cooperative window, then aborts and ends registered children (`ChildRegistry`, which holds shell
processes), and the process exits. `extension_bridge_call` runs its handler on `tauri::async_runtime::spawn_blocking`,
not on the gate's tracked pool, so today an in-flight bridge call is neither cancelled by a close nor waited for except
through the `VaultDb` it holds. A backend invocation is the same; but unlike a frame call it can run for the whole
wall clock and hold many calls.

**Decision.**

1. `backend::Gate::cancel_all()` sets every extension's cancel flag and refuses new entries with `cancelled`. It is
   never cleared: a closed vault session does not reopen in the same process. `app_setup` spawns a task on the gate that awaits `VaultGate::token().cancelled()` and calls it. The
   epoch callback, the runner and the dialogs of R12 and R13 all read that flag, so a running guest traps within a
   tick, a waiting call leaves its wait within 10 ms and a dialog is withdrawn.
2. Resources a backend starts (shell sessions, file watches, peer lobbies, model jobs, notifications) are the
   extension's, keyed by extension id, and end by the same code as when the frame starts them: on disable, remove and
   update (`end_all`, `close_all`), and at the close of the vault through the registered children and the process end.
   No new owner is introduced; a test starts each kind from a backend and asserts it is gone after `request_close` plus
   drain.
3. The test for SC-010 runs the drain with an invocation blocked in a worker and a started shell, and requires
   `DrainOutcome::Drained` within the cooperative window.

**Found while building T077 (2026-12-17).** `instances/close.rs::begin_close` ended only the model jobs
(`model_jobs().cancel_all()`); shells ended through the drain's `ChildRegistry`, but file watches, mail watches, peer
lobbies and notifications waited for the process to end, so a backend's watch could run through the whole drain. The end
now goes in the place that already owns the close: `ExtensionHost::end_all_running()` (the extensions that have a frame
or ever entered the backend gate, each through `registry::lifecycle::end_running`, the same function an update or a
disable uses), called from `begin_close` after the model jobs. No second owner. What is tested: the call that is blocked
in a dialog ends with `cancelled` at the close, its question is taken down, and no call enters afterwards
(`backend/close_tests.rs`, `backend/gate_tests.rs`). What is not tested per kind: each `end_all` has its own tests
(shell, watch, peers, mail) and the close calls them through one function; a test that starts every kind from a
component and asserts the drain outcome needs a shell and a model in the test rig and is left to the rig scene (T080).

**What is not promised.** A backend call that was running when the close started may have completed an effect (a
file write). The close does not undo it; it ends what is still running.

**Alternative.** Run backend invocations on `VaultGate::spawn_blocking` so the drain tracks them directly: the drain
already tracks them through `VaultDb`, and moving them changes the frame path's pool for one consumer. Not needed.

## R15. Closing the last frame: ask, then end or keep (FR-029 to FR-032)

**Finding (read from the code).** `extension_frame_close` (`commands/frames.rs`) ends, when the last frame of an
extension closes, its mail watches, shell sessions and peer state (`end_all`), its file watches (`fs.frame_closed`
with `last`) and the model jobs owned by that frame. The frontend calls it from `closeAsync` in
`src/composables/useExtensionFrame.ts`, which runs on tab close, on reload (`reloadAsync` closes and reopens) and on
unmount. The window manager already has a close guard: `tab.registerCloseGuard(() => ({reasonKey, confirmAsync}))`
(`src/lib/wm/types.ts`), shown by `wm/CloseConfirm.vue` through `useWmCloseConfirm.ts`. It is synchronous and a
two-way confirm (close or stay).

**Decision.**

1. **Host.** `ExtensionHost` gets `background_activity(extension_id) -> Vec<Activity>` (kind, id, started at, keepable)
   built from the registries that already own the kinds (`shells`, `fs.watches`, `peers`, `mail_watches`, `model_jobs`),
   and emits `extension-background-activity` `{extensionId, hasBackend, items}` to haex-vault's window whenever the set
   changes, so the frontend never has to ask at close time. A file watch authorized by a frame's chooser has
   `keepable: false`; it ends with that frame. Model jobs also have `keepable: false`.
2. **Close.** `extension_frame_close` gains `keep: bool` (default `false`, which is today's behaviour for every existing
   caller). When the extension has a backend, the frame is the last, and `keep` is `true`, only activity marked
   `keepable` is preserved; chooser-authorized file watches and model jobs end with the frame. A running backend invocation of the
   closing frame is cancelled by its frame's end in every case (FR-029).
3. **Question.** The frame composable registers an event listener and loads an activity snapshot when it mounts. It
   reconciles the snapshot with events received during the load so an earlier activity start cannot be missed. The
   composable registers a close guard only while the current activity says the extension has keepable activity and a
   backend. `CloseGuardResult` gets an optional `choices` (end, keep) that
   `CloseConfirm.vue` renders as two confirming buttons beside cancel; `confirmAsync` receives the choice, and
   `closeAsync` passes it as `keep`. A guard with no `choices` behaves as today. Reload calls `closeAsync` directly and
   does not run the guard, so it never asks; disable, update and removal end everything in the host as before.
4. **List.** A background activity view (a panel in the vault's settings or a window-manager popover, decided by the
   UI task) reads `extension_background_activity_list` and the event, and ends items through
   `extension_background_activity_end {extensionId, kind?, id?}`. The command routes to the existing `end_all` and
   per-item ends of each registry; it adds no second owner.
5. **Without a frame.** Kept shells keep running and their output is dropped (inventory below: the shell flow does not
   wait for a closed frame), file watch events and mail watch events have no receiver and are dropped, peer lobbies stay open.
   A new frame of the same extension does not take kept items over in this phase (stated as a limit in the contract).

**Why not keep model jobs (this phase).** A model job delivers its result to its frame as an event and keeps nothing
(spec 055, FR-028: after a job every table holds what it held before). Without a frame the result has no receiver, and
nothing in this phase writes it anywhere. A job that does research and stores the result in a table needs a trigger that
starts the backend when the job ends and hands it the result in memory, so that the backend stores it itself; that is the
later phase "background triggers without a window", not a rule against background jobs. It is listed in T062.

**Why not keep invocations.** An invocation lasts seconds and its result has no receiver without a frame; keeping it
needs a session without a frame, prompts without a frame and a way to deliver results, which is the later phase
"without a window". The operator agreed on 2026-12-12 that an invocation always ends.

**Scope.** Only extensions with a backend are asked (FR-022 keeps every other extension exactly as today). The guard
needs to know that, so the activity event carries `hasBackend`.

**Risk.** Keeping a shell without a frame is a power the extension did not have before (a process that outlives its
page). It is bounded by what the extension could already start (the same grant), by the user's explicit choice per
close, by the visible list and by the vault's close, and FR-031 states that it adds no right.

**Inventory (T083, read from the code on 2026-12-17).** One row per kind: how the registry lists and ends its items, and
what the item does when its last frame is gone.

| Kind       | Where, and the item's key                                                                    | List by extension                          | End one                                               | End all of the extension                              | Without a frame                                                                                                                                                                                                                                                                                | Changes that need an event                                                                             |
| ---------- | -------------------------------------------------------------------------------------------- | ------------------------------------------ | ----------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Shell      | `shell/session.rs` `ShellState`, session id (a UUID)                                         | none; `count(extension)` only              | none public (`lock().remove(id)` then `Session::end`) | `end_all`                                             | Runs on. `Flow::wait_for_room` does not wait for a closed frame, so the output is read and dropped and the shell does not stall (R15 step 5 said it would; corrected below). The exit event has no receiver. `start` refuses with no open frame, so a kept shell cannot be started without one | start (`session::start`), end (`Pump::run` removes the session, `end_all`, `close`)                    |
| File watch | `fs/watch.rs` `Watches`, `(extension, ruleId)`; `frame: Some` when only a chooser allowed it | none                                       | `stop(extension, rule)`                               | `end_all`                                             | Runs on. Events go through `emit_to_frames` and reach no frame. `frame.is_none()` is the `keepable` test. No watching on Android and iOS (the stub has no items)                                                                                                                               | start, `stop`, `end_frame`, `end_all`, `end_unless` (permission revoked), `end_under` (drive released) |
| Mail watch | `mail/watch.rs` `MailWatches`, `(extension, accountId, mailbox)`                             | none; `count(extension)` only              | `stop(extension, account, mailbox)`                   | `end_all`                                             | Runs on (IDLE or polling); `mail:new-messages` has no receiver. Ends on its own when the server refuses the login                                                                                                                                                                              | start (also a replacement), `stop`, `end_all`, `end_where` (revoked), `finish` (the run ended)         |
| Peer lobby | `peers/lobby.rs` `Lobbies`, lobby id within the extension                                    | none; `extensions()` lists extensions only | `lobby::close(peers, extension, lobby_id)`            | `Lobbies::close_all`, inside `PeerState::end_all`     | Stays open. A device that joins gets a channel; `PeerState::opened` asks haex-vault's window to open the extension and holds the channel's events, and the channel closes after `pending_open` (60 s) with no frame                                                                            | `lobby::open`, `close`, `close_all`                                                                    |
| Model job  | `model_jobs/state.rs` `JobRegistry`, `JobId`; owner is `(extension, frame)`                  | none (`pub(crate)`, no iterator)           | `cancel(id, owner)`                                   | none by extension; `cancel_owned_by(owner)` per frame | Cannot: it delivers its result to its frame as an event and keeps nothing (spec 055 FR-028)                                                                                                                                                                                                    | `start`, `finish`, `cancel`, `cancel_owned_by`, `cancel_all`                                           |

What the inventory means for T085:

1. **The kinds FR-030 settles can run without a frame** as assumed, with one correction: a kept shell does not stall on
   unacknowledged output (R15 step 5). Its output is read and dropped and the process runs on. That is what the user
   chooses when they keep it; the contract says so instead of promising a stall.
2. **No registry lists its items by extension, and none records a start time.** Each needs a read method (`list(extension)`)
   and a `started_at` field on its record; that is the smallest change and keeps each registry the one owner. Model jobs
   have a `deadline` only; a `started_at` joins it.
3. **No registry has a change hook, and `ExtensionHost` holds no emitter.** The event needs one: `ExtensionHost` gets a
   window emitter set once at setup (as `set_stream_origin` is), and `host.background_changed(extension)` recomputes the
   list and emits. Each place in the last column calls it. A change that ends many items at once (`end_all`,
   `end_running`) calls it once.
4. **Peers: only the lobby is keepable.** `PeerState::end_all` also ends channels, withdraws sent invitations and clears
   the prompt for received ones. FR-030 names lobbies; a channel exists to deliver messages to a frame (`hold` drops or
   ends it with `lost` once its queue is full), and an invitation waits for a person looking at the frame. So `keep`
   ends channels and invitations as before and leaves lobbies open: it needs a `PeerState::end_all_but_lobbies`. This is
   reported to the operator before T085.
5. **Model jobs end with the frame, by owner.** `cancel_owned_by` is per frame, which is right: jobs belong to a frame
   (the question never concerns them).
6. `end_running` (`registry/lifecycle.rs`) and `end_all_running` stay "end everything": disable, update, remove and the
   vault's close do not keep anything.
7. **The vault's close must find kept items too.** `ExtensionHost::end_all_running` (PR P) visits the extensions that have a
   frame or entered the backend gate. A kept item outlives its frame, so its extension may be in neither set, and the
   close would leave a shell or a lobby running (FR-027, SC-010). It also visits `extensions_with_activity()`, the
   extensions any registry lists, and the close test covers a kept item of an extension with no frame.

**Alternatives.** Ask in the host (a native dialog at `extension_frame_close`): the frame is already torn down, and the
tab cannot be kept open. Poll the host from the guard: the guard is synchronous. Keep by default and ask nothing: hides
running processes from the user.

## R16. Disable, update and remove: ask what to do with running calls (FR-033)

**Finding (read from the code).** `extension_set_enabled`, `extension_remove` and `extension_install` (an update replaces a
version) run their change through `host.backend_change` / `Gate::cancel_and_drain`, which sets the extension's cancel flag,
refuses new entries, waits for running invocations to end and then applies the change (`commands/manage.rs`,
`backend/gate.rs`). The UI calls them from `ExtensionManageView.vue`, `RemoveDialog.vue` and the install dialog.

**Decision.**

1. `ChangeMode { End, Wait }` on the gate. `End` is today's behaviour with R12 step 3 (cancel flag, short local calls
   awaited, long ones abandoned). `Wait` refuses new entries but does **not** set the cancel flag, so running
   invocations finish with their own results; they are bounded by the wall clock and by the 300 s of a user wait, so the
   wait is finite. `Gate::escalate(extension)` sets the flag, turning a waiting change into `End`.
2. A command `extension_running_work {extensionId}` returns `{invocations, userWaiting, kept:[{kind, id}]}` (the count of
   running invocations, whether one waits for the user, and the kept activity of R15) so the frontend can ask before it
   changes anything. The three changing commands take `running?: "wait" | "end"`; absent means `end`, which is what every
   caller without a user interface (and a change that is not started by the user) gets. `extension_change_escalate
{extensionId}` switches a waiting change to `end`.
3. The frontend asks in the three places, with one dialog (wait, end now, cancel) that names what else ends. While a change
   waits, the dialog stays and offers "end now". It asks only when a call runs (`invocations > 0`); kept activity alone
   ends with the change without a question, as it always did. A dialog of the extension is the proxy for "waits for the
   user"; an operating-system picker is not tracked.

**Why one mode on the gate and not a second mechanism.** The gate already owns "keep new calls out, wait for the running
ones, then apply" (R8); `Wait` is that without the cancel flag. The only new behaviour is that the flag is set later or
never.

**Risk.** A change that waits can take up to the wall clock (about 10 s) or, with a dialog open, 300 s; the dialog says so
and offers "end now". A frame that calls the extension's backend during the wait gets a typed error (`cancelled`
class), as it does during an `End` change.

**Alternative.** Always wait, with no question: a hung call could not be ended. Always end: loses work the user may want.

## Open points carried to tasks

- Exact fuel default (T055), compile-time numbers (R4, T055), and the Android numbers (R11, T003).
- The lines in the registry where update and disable call the gate (R8).
- The dev-mode path for a backend from a local file (R6): built with issue #1621.
- The list of inline methods (R12) and the exact bound of every method that can block, found by the inventory task
  (grep of `block_on`, `recv_timeout`, `blocking_` in `extensions/`).
- The rig scene location and shape, found when its task opens the rig folder (spec 108's T018 is the closest example).
