# Data model: An extension can ship a backend (WebAssembly, phase 1)

No table, no migration, no stored state is added. Everything below is a shape in the manifest or a value in memory.

## Manifest: `backend` (stored, signed)

Part of `haextension/manifest.json`, so it is covered by the bundle signature like every other field. Absent or `null`
means the extension has no backend (FR-022).

| Field                   | Type    | Rule                                                                                                        |
| ----------------------- | ------- | ----------------------------------------------------------------------------------------------------------- |
| `component`             | string  | A bundle path by the format's path rule, ends in `.wasm`, names a file of the bundle (FR-002, FR-003)       |
| `world`                 | string  | `haex:<name>@<major>.<minor>.<patch>`; must be a world the host lists (R3); else refused naming the version |
| `resources`             | object? | Optional request (FR-002). Known keys below; any other key refuses the manifest                             |
| `resources.wallClockMs` | integer | Positive; recorded, never raises a bound in this phase (FR-015)                                             |
| `resources.memoryMiB`   | integer | Positive; same                                                                                              |
| `resources.fuel`        | integer | Positive; same                                                                                              |

Rust view (`bundle/manifest.rs`): `Manifest.backend: Option<BackendDecl>` with `BackendDecl { component: String, world:
String, resources: BackendResources }` and `BackendResources { wall_clock_ms: Option<u64>, memory_mib: Option<u64>, fuel:
Option<u64> }`. As for other optional fields, a wrong-typed block that `haex-bundle` accepted cannot occur; the view
reads only what the format already checked.

## Invocation (in memory, lives for one call)

| Field              | Notes                                                                                                                                                                                                                                                            |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| caller             | the `CallContext` of the frame that made the call: session, database, host. The only source of identity (FR-013)                                                                                                                                                 |
| kind               | `call` in this phase; `tool`, `event`, `timer` are later kinds of the same invocation                                                                                                                                                                            |
| operation, payload | what the frame sent (the operation reaches the component as `name`); the payload is JSON, at most 4 MiB (FR-019)                                                                                                                                                 |
| clock              | the shared `InvocationClock`: `accepted_at + wall clock limit`, queue time inside it (FR-018). It moves forward by the time a call spends waiting for the user (FR-028). Readers: the epoch callback, `host_call`, the scheduler, `CallContext.backend_deadline` |
| cancel             | the extension gate's flag, set by update, disable, removal and the vault's close (FR-020, FR-027)                                                                                                                                                                |
| first host error   | the first `1004` or `1002` a `host.call` returned during this invocation (R7)                                                                                                                                                                                    |
| outcome            | a result, or one `InvocationError` (FR-017)                                                                                                                                                                                                                      |

Lifecycle: accepted → waiting (optional) → running → ended. Nothing outlives "ended": the `Store` and instance are
dropped, so memory is released (FR-016).

## Bounds (`backend/limits.rs`)

See research R5 for the values. Two structs, each with a `DEFAULT` associated constant: `RunBounds` (wall clock, memory,
fuel, fuel per host call, payload, result, component size) and `QueueBounds` (running and waiting counts, device-wide and
per extension). No per-extension, per-device or stored value in this phase. The value a user sets per extension arrives in
phase 2 as fields of `ExtensionLimits` and `sql::exec::Limits` (`registry/limits.rs`, `sql/exec.rs`); `RunBounds` is then
built from them.

## Invocation error (FR-017)

`InvocationError` is an enum with one variant per class: `NoBackend`, `Timeout`, `OutOfCpu`, `OutOfMemory`,
`PermissionDenied`, `BackendFailure(message)`, `InvalidPayload`, `InvalidResult`, `ResultTooLarge`, `Busy`, `Cancelled`.
It maps to a `BridgeError` as in research R9; the `details.class` string is the stable name.

## Compiled component cache (in memory, per process)

`HashMap<ComponentHash, Arc<InstancePre>>` inside `BackendRuntime`, behind a mutex. Key: SHA-256 of the component
bytes. Filled on the first call after a process start (R4), emptied per extension by the gate on update, disable and
removal (R8). Never persisted.

## Scheduler state (in memory)

`running` (device count), `running_by_ext`, `waiting_by_ext: queue of waiters` with the extension id and the deadline of
each waiter. Bounds from `QueueBounds`. Round-robin cursor over extensions with waiters (R5).

## Host call in flight (in memory, one per non-inline host call)

A worker job for one `host.call`: the method, a clone of the `CallContext`, a result slot, and a `WaitScope` with two
flags: `user_waiting` (set by `blocking::user_wait`) and the cancel flag shared with the invocation. The invocation's
thread polls the slot every 10 ms. Dropped with the invocation; the worker ends by its own bound (research R12).

## Background activity (in memory, derived)

Not stored: computed from the registries that own the kinds (`shells`, `fs.watches`, `peers`, `mail_watches`,
`model_jobs`). One item: `{extensionId, kind, id, startedAt}`; per extension also `hasBackend`. Pushed to the window as
`extension-background-activity` when the set changes. A kept item has no frame; it is still owned by its extension and
ended by the same registry code (research R15).

## Gate (in memory, per extension)

`RwLock<()>` and `AtomicBool cancel`. Read side held by every accepted invocation; write side taken by update, disable
and removal (R8). `Gate::cancel_all()` sets every flag and refuses new entries; it runs once when the vault's close
starts and is never undone (R14).

## Relations

- `Manifest.backend` → one component file in the bundle (`extension_bundle_files`, already stored and hashed).
- An invocation → exactly one extension (the session's); an extension → at most one backend.
- Nothing refers to a database row of this feature, because none exists.
