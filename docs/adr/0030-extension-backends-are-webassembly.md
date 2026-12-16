# An extension's backend is a WebAssembly component that haex-vault runs

Status: accepted
Date: 2026-12-04

## Decision

A haextension is a signed web bundle that runs in a sandboxed iframe (ADR-0004). It may also ship a
**backend**: one WebAssembly component in the bundle, named in the manifest's `backend` block and run by
haex-vault in wasmtime. The backend has **no rights beyond its extension's manifest**. Native code is out of
scope, in the vault process and as a helper process.

- **One export, one import.** The component exports `handle`, which takes one invocation (JSON) and returns a
  result or an error (JSON). It imports one function, `host.call`, which goes through the same deny-by-default
  dispatch as the frontend bridge: the same allowlist, permission checks and two-layer SQL check
  (ADR-0008). There is no second API surface. `backend.call` is not available to a backend, so a backend cannot
  start an invocation. (The first version of this ADR also left out the methods that open a window of their own;
  see the amendment below.)
- **Identity.** The caller of a host call is the extension that owns the invocation, taken from the session the
  invocation started in, never from a payload.
- **Stateless.** Every invocation gets a fresh instance. State lives in the database and the KV store.
- **Bounded.** Every invocation runs under a wall clock, a fuel budget and a memory cap, and a trap in the guest
  never takes the host down. Time spent waiting for a permission answer does not count, because the prompt ends
  the call and the caller repeats it.
- **Where it is checked.** The shape of the `backend` block is checked by `haex-bundle` (the `haex` tool at
  signing, haex-vault at install). Whether the component is valid and fits the world is checked only by
  haex-vault, which compiles it.

The design is `docs/plans/2026-12-04-wasm-backend-design.md`; the first version is spec 110.

## Rationale

- **The vault process holds the database key, the identity seed and credentials.** Native code of an extension,
  loaded in that process, would bypass every chokepoint of ADR-0004, ADR-0007 and ADR-0008. A helper process
  needs a per-operating-system sandbox, which is a large cost for the first version.
- **A signature names an author, it limits no behaviour.** The bundle signature (ADR-0008) says who shipped the
  file. Only the runtime can bound what it does.
- **Platforms do not allow downloaded executables.** iOS forbids loading downloaded executable code, and Android
  restricts executing files from writable app directories. A WebAssembly module is data to the platform; the
  device compiles it into anonymous memory. The compiler runs on Android (spec 110 research R11, measured on an
  aarch64 phone).
- **One permission model.** The user confirms the manifest once; the backend uses the same grants, so nothing new
  needs explaining and nothing new can be granted by shipping code.

## Consequences

- haex-vault gains a trusted dependency, wasmtime with its compiler (about 4 MB on aarch64). Its version is
  pinned, and a security advisory for it is a reason to ship a release.
- The bundle format and the client change in a second repository (`haex-space/vault-sdk`); cross-repo references
  stay pinned to full commit SHAs.
- Authors compile to `wasm32-unknown-unknown` and turn the module into a component (`wasm-tools component new`).
  A `wasm32-wasip2` build imports `wasi:` interfaces the host does not provide and is refused at install.
- A permission prompt ends the invocation and the caller repeats it from a clean state, so an author puts the
  requests that may prompt before the first write.
- **Not decided here, later phases:** per-device resource configuration and a device pool, the resource lines of
  the permission dialog, background triggers, agent tools without a window, device interfaces (USB, serial,
  smart cards), and a long-lived instance. A native helper may be reconsidered if real demand appears.

## Amendment 2026-12-12: parity with the frame

The first version limited a backend to a list of methods that needed no window and held nothing after the call. The
operator withdrew that limit: a backend does everything its extension may do through its permissions, and nothing more.

- **Methods.** Every method the frame may call is available to a backend, with the same checks, prompts and effects.
  The single exception is `backend.call` (recursion). The list of exceptions is pinned by a test, so a method that is
  added to the bridge is available to backends without a second edit. A backend still has no right of its own.
- **Prompts.** A request that needs a permission the extension lacks raises the extension's permission dialog, as the
  frame's request does. An invocation is started by an open frame in this phase; a later phase without a frame opens the
  extension's window for the dialog.
- **Bounds hold for blocking calls.** Every host call that is not local and quick is bounded by the invocation's
  wall clock, the extension's cancel flag and the frame's end. While a call waits for the user, the wall clock and the
  fuel stand still and the wait has its own bound (300 s). A change of the extension (update, disable, removal) first
  closes it to new work, waits for short local calls that are already running, and abandons long ones.
- **End of the session.** Closing, locking or logging out of the vault cancels every invocation; everything a
  backend started ends with the session. Before that, it belongs to the extension and ends as it does when the frame
  started it: with the last frame, unless the user keeps it (see below), and a model job always with its frame.

- **Disable, update, remove.** If a backend call is running, the user is asked to wait for it, end it now, or cancel the
  change. Waiting keeps new calls out and lets the running ones finish; a change that is not started by the user ends them.
- **Closing the last frame.** For an extension with a backend and running activity (shell, watch, peers, mail watch), the user is
  asked to end it, keep it, or leave the tab open. A running invocation always ends. Kept activity is
  listed where the user can end it and ends at the vault's close. Extensions without a backend are unchanged. A model job
  ends with its frame in this phase: its result goes to the frame and nothing of a job is kept (spec 055). Letting it
  finish without a frame needs a completion trigger that hands the result to the backend, which is the later phase.

Consequences: the review burden of a new bridge method now includes "what does it do when a backend calls it twice from a
clean state, and can it block". A native picker of the operating system cannot be withdrawn by the host; the call
ends and the picker's late answer is dropped. Detail: spec 110 (FR-009, FR-010, FR-025 to FR-028) and its research R6
and R12 to R14.
