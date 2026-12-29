# Extension backends in WebAssembly: design

Date: 2026-12-04. Status: proposed; the decision is recorded in
[ADR-0030](../adr/0030-extension-backends-are-webassembly.md). Builds on [ADR-0004](../adr/0004-extension-protocol-split.md),
[ADR-0008](../adr/0008-extension-bundle-signature-and-sql-authorizer.md) and
[ADR-0001](../adr/0001-device-scoped-data-convention.md).

## Problem

A haextension is a signed web bundle that runs in a sandboxed iframe. Everything it does is frontend
code, so it is limited to what a browser frame can do. Three gaps follow:

- **Compute.** Heavy work (parsing, compression, media, crypto) runs on the UI thread or in a worker,
  and only while the extension's window is open.
- **Background logic.** Nothing runs without a window. An agent tool call needs an open window too
  (ADR-0004, direction A), so haex-vault opens one minimized.
- **Devices.** There is no path to hardware (USB, serial, smart cards).

Protocols are not a gap: haex-vault already offers them as host functions.

## Decision

An extension may ship a **backend**: a WebAssembly component (Rust is the first-class source language),
run by haex-vault in wasmtime. It is sandboxed by construction, portable across every platform the
vault runs on (including Android), and has **no rights beyond its extension's manifest**.

Native code is out of scope, in-process or as a helper process. Reasons: it would bypass every
chokepoint of ADR-0004, 0007 and 0008 (the vault process holds the database key, identity seed and
credentials); a signature names an author, it does not limit behaviour; iOS forbids loading downloaded
executables and Android restricts executing from writable app directories; and a per-OS sandbox is
a large cost. A native helper may be reconsidered if real demand appears. It is not designed here.

## Runtime and identity

- One wasmtime `Engine` per process, one `Store` per invocation. Epoch interruption, fuel and a memory
  limiter bound every invocation.
- The bundle manifest gets a `backend` block: path to the `.wasm`, the WIT world version, the triggers
  (call, tool, event, timer) and the requested resources (below). The ADR-0008 signature already
  covers the file, because it lists the SHA-256 of every archive entry. No new signing scheme.
- The portable `.wasm` ships in the bundle. The compiled form is host-specific and is cached locally at
  install, never in the bundle.
- **The caller is the extension in the `Store` context, never the payload.** Host functions read the
  extension id from there (same rule as ADR-0004).
- iOS forbids JIT; there only wasmtime's interpreter (Pulley) could run. Not checked, not needed
  until iOS is a target.

## Invocation model: stateless

Every invocation gets a fresh instance (`InstancePre` plus the pooling allocator). State lives in the
database and KV store only. The host may unload anything at any time. This also suits mobile, where
the OS ends the app without notice, and it makes limit changes trivial: a new limit applies to the next
invocation, nothing needs migrating.

A long-lived instance is a possible later extension. It is not part of this design.

One export, `handle(invocation) -> result`. An invocation is a variant of:

| Kind    | Source                                          |
| ------- | ----------------------------------------------- |
| `call`  | the extension's iframe, through the bridge      |
| `tool`  | the agent (direction A), without an open window |
| `event` | a host event the manifest subscribed to         |
| `timer` | a schedule the manifest declared                |

Payloads are JSON, as in the bridge.

## Host API: one generic import

The guest imports `host.call(method, params_json) -> result<string, error>`. It goes into the same
deny-by-default `dispatch` as the frontend bridge, so permission checks and the two-layer SQL check
(parser pre-check and SQLite authorizer, ADR-0008) are the same code. There is no second API surface.

- A backend may call every bridge method its frame may, with the same checks and the same prompts; only
  `extension_backend_call` is withheld. This replaces the first version's 13-method list, which kept dialogs,
  pickers, files, the network and the shell away from backends (amendment of 2026-12-12: spec 110 FR-025,
  research R6, ADR-0030). Every host call is bounded by the invocation's clock, except while it waits for the user.
- `backend.call` is not available to a backend, so a backend cannot start an invocation, its own included.
- The vault-sdk wraps `host.call` in typed Rust functions. Typed WIT interfaces may replace single
  capabilities later if the typing is missed; that is not needed for the first version.

## Permissions

**A backend has no rights of its own.** Every host call is checked against the extension's confirmed
manifest grants, whatever started the invocation. A manifest change that adds permissions or
resources needs a new confirmation (ADR-0004).

- `call` from the iframe: a user is present, so the existing prompt behaviour applies. It is the same
  dialog, in the name of the extension, whether the frame or its backend asks. Time spent waiting for the
  answer does not count against the invocation's limits.
- `tool`, `event`, `timer`: nobody is there to ask. Only what the install confirmed passes. Anything
  else is denied without a prompt, and the denial is logged.

## Resources

> Spec 129 built the per-extension, per-device part: the manifest requests run time and memory, the user confirms it and
> can change it per device, and the device computes a memory ceiling. It dropped the CPU request (computation follows the
> run time, default 60 s), a settable device ceiling and a settable device pool. Parallel invocations and the background
> budget are not built. The text below is the design as of 2026-12-04.

The manifest's `backend.resources` states what the extension would like: wall clock per invocation,
memory, CPU (fuel), parallel invocations, and a budget over a time window for background work (CPU
seconds per hour). The permission dialog shows these next to the permissions and the user confirms
both. The user can change every value afterwards.

There are three layers, and the lowest value wins:

```
effective = min( value the user confirmed for this extension on this device,
                 the extension's ceiling on this device,
                 what is left in the device pool )
```

- **Per extension and device:** the confirmed values.
- **Device pool:** all backends together may use at most a share of the device (CPU, RAM, parallel
  instances). A full pool queues the invocation or fails it with `BudgetExhausted`.
- **Default ceiling:** 50 % of the device's total RAM and logical cores, not of what is free right
  now (free memory fluctuates). Detection can build on `hardware/fit.rs` and `tiers.rs`. The user can
  change the ceiling per device.
- **Fail closed:** a device without a row uses the computed default, never "unlimited".

A background budget bounds what a per-invocation wall clock cannot: a timer every minute with 30
seconds each would keep a phone awake all day.

When the effective value is below the request, the UI shows the extension as throttled. A manifest
states only what it would like, never a minimum: a throttled extension runs with what it gets.

### Queue when the pool is full

Short and bounded. The numbers are starting values, configurable like the other limits.

- At most 32 waiting invocations device-wide and 4 per extension, so one extension cannot fill the
  queue. Order is FIFO, round-robin across extensions.
- Time in the queue counts against the caller's wall clock. An invocation that does not get its turn
  in time fails with `BudgetExhausted`.
- `timer` and `event` invocations are not stacked: a timer that finds the pool full is skipped, and one
  already waiting for the same extension is merged. Otherwise a pause would release a pile of runs
  one after another.

### Storage

Rows follow ADR-0001: CRDT-tracked, composite primary key with `vault_device_uuid`, FK to
`known_devices`. The per-extension limits extend the existing `extension_limits` (`registry/limits.rs`), which
already holds the limits a user sets per extension in the settings; the device scoping is added there. A new
table holds the device ceilings and the pool. All of it is synced, so the user can set the phone's values from the
desktop. They are core tables: extension SQL never reaches them (ADR-0008), so a guest cannot raise its own limits.
(Found by consulting the code graph and decided with the operator on 2026-12-04; spec 110 research R5.)

## Errors

A trap in the guest never takes the host down. Classes: `Timeout`, `OutOfFuel`, `OutOfMemory`,
`PermissionDenied`, `BudgetExhausted`, `GuestTrap`. They are written to the extension's logs and
returned to the caller as a typed error. An agent tool call gets a tool error.

## Tests

As for ADR-0008, each layer must stop the corpus on its own:

- a guest calling a method that is not allowlisted, a table it holds no grant for, a core table
- an infinite loop, memory growth past the limit, too many parallel invocations, an exhausted
  background budget
- a background invocation needing a permission the manifest lacks
- limit arithmetic: `min` of the three layers, the 50 % default, fail-closed without a row
- a rig scene on desktop; Android after

## Phases

1. Runtime, the `backend` manifest block, `host.call`, `call` from the iframe.
2. Resources: config tables, dialog, per-device ceiling and pool.
3. Background triggers (`timer`, `event`) and agent tools without a window.

Device interfaces (USB, serial, PC/SC) as host capabilities come later, when a concrete device needs
them. They would keep the driver logic in the guest and the transport in the host, with a permission
per device.

## Not decided

- The WIT world name, versioning and how the vault-sdk exposes it.
- Wasmtime's size on Android (aarch64). A desktop measurement exists (see Binary size); the Android
  number is to be taken in phase 1.

## Binary size

Measured 2026-12-04 on x86_64 Linux: an empty program with wasmtime (`runtime`, `cranelift`,
`component-model`, `pooling-allocator`), `opt-level = "z"`, LTO, stripped, is 5.7 MB. Without the
compiler (runtime only) it is 0.57 MB, but that variant can only load precompiled native code, which
this design rules out: the bundle carries portable `.wasm` and the device compiles and validates it.
So the cost to plan for is about 6 MB. WASI, WIT bindings and the host adapters add to it; not
measured.
