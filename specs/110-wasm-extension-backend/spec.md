# Feature Specification: An extension can ship a backend (WebAssembly, phase 1)

**Feature Branch**: `docs/wasm-backend-design`

**Created**: 2026-12-04

**Status**: Implemented (amended 2026-12-12: the backend gets full parity with the frame, see Clarifications; open: T057 part 2 and the close-out T060 to T062)

**Input**: User description (operator, 2026-12-04): phase 1 of the extension backend. A haextension may ship a
backend as a WebAssembly component that haex-vault runs. In scope: the runtime (one engine per process, a fresh
instance per invocation, no state kept between invocations, bounds on wall-clock time, CPU and memory); a `backend`
block in the bundle manifest (path to the component, the version of the interface it was built for, the resources it
would like); one entry point the host calls (`handle`); one generic host function the component calls
(`host.call(method, params)`), which goes through the same deny-by-default dispatch, permission checks and two-layer
SQL check as the frontend bridge; and calling the backend from the extension's frame (`backend.call`). The backend has
no rights beyond its extension's confirmed manifest grants. Out of scope (later phases): per-device resource
configuration and the device pool, the resource part of the permission dialog, background triggers (timer, event),
agent tools without a window, device interfaces (USB, serial, smart card), native helpers. Phase 1 uses fixed
host-side default limits. The design is
[`docs/plans/2026-12-04-wasm-backend-design.md`](../../docs/plans/2026-12-04-wasm-backend-design.md); it builds on
[ADR-0004](../../docs/adr/0004-extension-protocol-split.md) and
[ADR-0008](../../docs/adr/0008-extension-bundle-signature-and-sql-authorizer.md); the decision is recorded in
[ADR-0030](../../docs/adr/0030-extension-backends-are-webassembly.md).

**Amendment input** (operator, 2026-12-12): the backend MUST be able to do everything its extension may do through
its permissions, and MUST NOT be able to do more. It is not limited to a short list of methods. A request that needs a
permission the extension does not hold raises the permission dialog of the extension, as a request from the frame does.
Whatever a backend starts must end when the user logs out of the vault or closes it.

**Amendment** (spec 123, 2026-12): the one exception to full parity is the WebSocket. A connection belongs to the frame
that opened it and ends with that frame (spec 123 FR-010), which a backend does not have, so the four
`extension_web_socket_*` calls are not offered to a backend and answer as an unknown method (FR-020). Plain HTTP,
including the loopback and local-network classes, stays at parity.

## Background

A haextension is a signed web bundle that runs in a sandboxed frame. All of its logic is frontend code, so it is
limited to what a browser frame can do, and it runs only while its window is open. Three things an extension author
cannot do today follow from that: heavy computation without freezing the interface, logic that runs outside the
extension's own window, and anything a browser sandbox does not offer. Protocols are not among them; haex-vault
already offers those as host functions.

This spec adds the first part: an extension can ship a second artifact, a backend, that haex-vault runs on the
device when the extension's own frame asks. The backend is sandboxed by construction: it can do only what the host
offers it, and the host offers it nothing the extension could not already ask for. It is not a way to run native
code. This phase gives extension authors computation outside the interface thread and a place for logic that does
not depend on the frame's code. It does not yet run without a window, does not yet let the user tune its limits, and
does not yet offer devices; those are later phases of the same design.

Three decisions from the design shape the scope:

- **The backend has no rights of its own, and no fewer than its extension.** Every request it makes is checked
  against the confirmed manifest grants of its extension, exactly as a request from the frame is. There is no second
  permission model and no second list of methods: whatever the frame may call, the backend may call, with one
  exception that guards against recursion (FR-024).
- **Nothing is kept between invocations.** Every call starts from a clean state. Anything an extension needs to keep
  goes into its own database tables or key-value store, which the host already provides. This keeps the behaviour
  the same on a phone, where the system can end the app at any moment.
- **Limits are fixed in this phase.** The manifest may state what the extension would like, and haex-vault checks and
  records it, but the limits that apply are the host's own defaults. Raising them needs the user's confirmation,
  which is a later phase.

## Clarifications

### Session 2026-12-04

- Q: When a backend request needs a permission the manifest did not declare, does it prompt or is it refused? → A:
  It prompts the user with the same dialog as always, in the name of the extension. The backend is the extension's
  extended arm, so the user does not need to know whether the frame or the backend asks; the dialog must show which
  extension asks for which permission.
- Q: May a backend call its own backend through the host function? → A: No. A backend must not call itself
  recursively; `backend.call` is not available to a backend.
- Q: What happens to calls over the limit of concurrent invocations? → A: They wait in a short bounded queue (device-wide
  and per extension). The time in the queue counts against the caller's wall-clock bound. A call that is not served in
  time, or finds the queue full, fails with the error class `busy`.
- Q: What happens to running and waiting calls when the extension is updated or removed? → A: They are cancelled and
  fail with a typed error (class `cancelled`). Only then does the new version apply, or the extension is gone.

### Session 2026-12-12

- Q: Which host methods may a backend call? → A: All that the frame may call, with the same checks, the same prompts
  and the same effect. The only exception is `backend.call` (FR-024). The earlier fixed list of methods (database,
  key-value storage, log, context) is dropped, and so is the rule that excludes methods that show a window.
- Q: Who is asked when a backend needs a permission its extension does not hold? → A: The user, with the permission
  dialog of the extension, exactly as for the same request from the frame. In this phase an invocation is always
  started by an open frame, which is where the dialog is raised.
- Q: What happens to things a backend starts (a shell session, a file watch, a peer lobby, a model job)? → A: They
  belong to the extension as if its frame had started them, and end under the same conditions. In addition, nothing a
  backend runs or started MUST outlive the vault session: logging out, locking or closing the vault ends all of it.
- Q: What happens when the user closes the last frame of an extension that still has activity running? → A: The user
  is asked, and chooses between ending it, keeping it, and not closing. The question covers the activity of the
  extension that can run without its frame (shell sessions, file watches not authorized by a frame's chooser, peer
  lobbies, mail watches), whether its frame or its backend started it, and is asked only for an extension that has a
  backend. Model jobs and chooser-authorized file watches end with the frame without a question. A backend invocation that is still running is not part of
  the choice: it ends with `cancelled` whenever its frame closes, because it lasts seconds and nobody is left to receive
  its result. What is kept runs without a frame, is listed in one place where the user can end it, and ends at the
  latest when the vault closes.
- Q: What happens when the user disables, updates or removes an extension whose backend still runs something? → A: The
  user is asked whether to wait for the running calls to finish or to end them now. While waiting, the extension takes
  no new calls, and the user can still choose to end them. Without a user interface in the loop (a change that is not
  started by the user) the calls are ended. This applies to all three changes.
- Q: Which kinds of activity may the user keep? → A: Shell sessions, file watches, peer lobbies and mail watches. A model
  job always ends with its frame, because its result has no receiver without one. The question is asked only for an
  extension that has a backend, so an extension without a backend behaves exactly as before (FR-022).
- Q: How does a dialog or a picker called from a backend meet the wall-clock bound, when the user needs longer than
  the bound? → A: The wall-clock bound and the CPU fuel stand still while the call waits for the user. The wait has
  its own upper bound (the value is decided in planning) and ends at once when the frame closes, the extension is
  updated, disabled or removed, or the vault is locked or closed.
- Q: How is a method that can block (network, files, shell, mail, model) held to the wall-clock bound? → A: Every
  such method honours the invocation's deadline and cancellation, so the bound holds for the whole invocation and not
  only between host calls.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - The frame calls its backend and gets an answer (Priority: P1)

An extension author builds an extension whose frame sends a request to the extension's backend (for example, a large
text to parse) and shows the result. The backend is a WebAssembly component in the bundle, declared in the
manifest. The frame calls it by name with a JSON payload and receives a JSON result or a typed error.

**Why this priority**: This is the feature. Without a working call from the frame to a shipped backend there is
nothing else to build on, and it is the smallest slice that gives an author something real: computation off the
interface thread, in a language other than JavaScript.

**Independent Test**: Install a test extension whose backend echoes and transforms its payload. Call it from the
frame. The result arrives, and the frame stays responsive while a long computation runs.

**Acceptance Scenarios**:

1. **Given** an installed extension whose manifest declares a valid backend, **When** its frame calls the backend with
   a JSON payload, **Then** the backend runs once and the frame receives the JSON result.
2. **Given** the same extension, **When** its frame calls the backend twice in a row, **Then** the second call sees
   nothing the first call kept in memory.
3. **Given** the same extension, **When** the backend fails (an error it returns, or a crash inside it), **Then** the
   frame receives a typed error naming the class of failure, and haex-vault and the extension's frame keep running.
4. **Given** an extension without a `backend` block, **When** its frame calls the backend, **Then** the call fails
   with a typed error saying the extension has no backend.

---

### User Story 2 - The backend can do only what its extension may do (Priority: P1)

A vault owner installs an extension and confirms its permissions once. The extension's backend then reads and writes
the extension's own data and, where the owner granted it, other data, using the same host functions the frame uses.
Whatever the extension was not granted, the backend cannot do either, however the backend is written.

**Why this priority**: The backend runs code the vault owner did not write and that cannot be inspected by looking at
the page. The feature is only acceptable if it adds no rights. This is a security property and belongs in the first
slice, not a later one.

**Independent Test**: Run a test backend that tries every host method of the dispatch table, a table it holds no
grant for, and a core table. Each gets exactly the outcome the same request from the frame gets: it passes where the
frame's would, it prompts where the frame's would, and it is refused where the frame's would be.

**Acceptance Scenarios**:

1. **Given** a backend that calls a host method the frontend bridge does not offer, **When** it runs, **Then** the
   call is refused and nothing is executed.
   1a. **Given** a backend whose extension holds the permission for a host method the frame may call (for example a
   network request, a file read or a shell), **When** the backend calls it, **Then** it runs with the same effect as the
   same call from the frame.
2. **Given** a backend that reads a table of another extension it holds no grant for, **When** it runs, **Then** the
   user is asked as for the same read from the frame and the answer decides. A read of any table of haex-vault itself
   is refused whatever the answer, because no grant can reach core tables.
3. **Given** a backend that calls a host method needing a permission the manifest never declared, **When** the
   invocation was started by a call from the extension's frame, **Then** the user is asked with the same dialog as
   for the same request from the frame, in the name of the extension, and the request passes or is refused by the
   answer.
4. **Given** a backend whose extension holds a confirmed grant, **When** the backend uses that grant, **Then** the
   call passes and has the same effect as the same call from the frame.
5. **Given** a host method that shows something to the user (a dialog, a picker), **When** a backend calls it during
   an invocation started by an open frame, **Then** it is shown by that frame as if the frame had called it. If the
   frame is closed, the call fails with a typed error and nothing is shown.
6. **Given** a backend that passes another extension's identity in its payload, **When** it runs, **Then** the host
   still treats every request as coming from the extension the backend belongs to.
7. **Given** a backend that calls `backend.call` through the host function, **When** it runs, **Then** the call is
   refused as a method that does not exist for backends, and no second invocation starts.
8. **Given** a backend that started a shell session, a file watch or a model job, **When** the user logs out of the
   vault, locks it or closes it, **Then** the invocation, if it still runs, is cancelled and everything the backend
   started has ended before the vault finishes closing.
9. **Given** a backend blocked in a slow host call (a network request that does not answer), **When** the wall-clock
   bound passes, **Then** the call is ended and the invocation fails with the `timeout` class within the bound of
   SC-002.
10. **Given** a backend that calls a dialog or a picker, **When** the user answers after longer than the wall-clock
    bound, **Then** the backend receives the answer and the invocation goes on within the rest of its bound.
11. **Given** the same call, **When** the user does not answer within the wait bound, or the frame closes first,
    **Then** the call fails with a typed error, a dialog of haex-vault is withdrawn, and the answer of a picker of the
    operating system, which stays open until the user closes it, is dropped.

---

### User Story 3 - A broken or hostile backend cannot hurt the vault (Priority: P1)

An extension's backend loops forever, grows its memory without end, or calls the host in a tight loop. The vault
stays responsive, the call ends with an error, and other extensions and the vault itself are unaffected.

**Why this priority**: A backend is third-party code running inside the vault's process. Containing it is part of
what makes it acceptable to run at all.

**Independent Test**: Run test backends that loop forever, allocate until refused, and spend CPU without waiting.
Each call ends within the limits, and the vault's interface stays responsive throughout.

**Acceptance Scenarios**:

1. **Given** a backend that never returns and waits on the host (a loop of requests that take time), **When** it runs,
   **Then** the call ends with a timeout error shortly after the wall-clock limit. A backend that never returns and
   burns its CPU bound first (pure computation, or a loop of very cheap requests) ends earlier with the CPU error of
   the next scenario.
2. **Given** a backend that computes without calling the host, **When** it exceeds the CPU bound, **Then** the call
   ends with a distinct error.
3. **Given** a backend that grows its memory, **When** it passes the memory limit, **Then** the call ends with a
   distinct error, and the memory is released.
4. **Given** several backends running at once, **When** one of them misbehaves, **Then** the others finish normally.

---

### User Story 4 - An extension author declares and ships the backend (Priority: P2)

An extension author adds a `backend` block to the manifest and the component to the bundle. At install, haex-vault
checks the declaration, the interface version and the component itself, and refuses what does not fit, with a
message that says why. The bundle's signature covers the component, so it cannot be swapped.

**Why this priority**: Stories 1 to 3 need a test extension, which needs this. It is P2 because the shape of the
manifest block can be fixed while the runtime is being built, but it must be finished before the first real
extension ships a backend.

**Independent Test**: Install bundles with a valid block, a missing file, a component built for an unknown interface
version, a malformed resource request and a component that is not valid. Only the first installs; each of the others
is refused with a specific reason.

**Acceptance Scenarios**:

1. **Given** a bundle whose manifest names a component and an interface version haex-vault supports, **When** it is
   installed, **Then** the extension installs and has a backend.
2. **Given** a manifest whose `backend` block names a file that is not in the bundle, **When** it is installed,
   **Then** installation is refused and the reason names the missing file.
3. **Given** a component built for an interface version haex-vault does not support, **When** it is installed,
   **Then** installation is refused and the reason names the version.
4. **Given** a bundle whose component was changed after signing, **When** it is installed or started, **Then** the
   signature check fails as it does for any other file of the bundle.
5. **Given** a manifest that requests resources, **When** it is installed, **Then** the request is validated and
   recorded, and the limits that apply are still the host's defaults.

---

### User Story 5 - Closing the last frame asks what to do with what still runs (Priority: P2)

A user closes the tab of an extension whose backend or frame has started a shell session, a file watch, a peer lobby or a
mail watch that is still running. haex-vault asks what to do with it: end it together with the tab, keep it running, or
not close the tab. A model job, and a file watch the user authorized through a chooser of that frame, end with the frame
without a question. A kept activity shows up in a list of background activity, from which the user ends
it later. Closing the vault ends all of it.

**Why this priority**: With a backend, an extension can start work that outlives its page; ending it silently, as
today, loses work, and keeping it silently hides it. The user decides, and can see what is left. It is P2 because the
backend works without it.

**Independent Test**: Install a test extension with a backend, start a shell and a file watch from it, close its tab and
choose each answer in turn.

**Acceptance Scenarios**:

1. **Given** an extension with a backend that has a running shell session, **When** the user closes its last tab, **Then**
   haex-vault asks whether to end the activity, keep it, or leave the tab open.
2. **Given** the question, **When** the user chooses to end, **Then** the tab closes and everything the extension runs
   has ended.
3. **Given** the question, **When** the user chooses to keep, **Then** the tab closes, the activity goes on without a
   frame, and the list of background activity shows it with its kind, its extension and when it started.
4. **Given** a kept activity, **When** the user ends it from the list, **Then** it ends and leaves the list. **When** the
   extension is disabled, updated or removed, or the vault is closed, **Then** it ends as well.
5. **Given** the question, **When** the user chooses to leave the tab open, **Then** nothing ends and the tab stays.
6. **Given** an extension with a backend and nothing running, or an extension without a backend, **When** the user closes
   its last tab, **Then** no question is asked, and an extension without a backend behaves as before.
7. **Given** a backend invocation that is still running when its frame closes, **When** the tab closes, **Then** the
   invocation ends with `cancelled` whatever the user chose.
8. **Given** a tab that is reloaded, **When** its frame closes and opens again, **Then** no question is asked.

---

### User Story 6 - Disabling, updating or removing asks what to do with running calls (Priority: P2)

A user disables, updates or removes an extension whose backend is in the middle of a call, or waits for an answer in a
dialog it showed. haex-vault asks whether to wait for the running calls to finish or to end them now, and says what else
ends with the change (kept shell sessions, watches, peer lobbies, mail watches).

**Why this priority**: Ending a call at once can lose work the user did not mean to lose; waiting forever is not
acceptable either. The user knows which they want. It is P2 because ending is a safe default.

**Independent Test**: Install a test extension whose backend runs a call that takes several seconds, disable it, and
choose each answer in turn.

**Acceptance Scenarios**:

1. **Given** an extension with a backend call that is running, **When** the user disables, updates or removes it, **Then**
   haex-vault asks to wait, to end now, or to cancel the change, and names what else ends with the change.
2. **Given** the question, **When** the user chooses to wait, **Then** the extension takes no new calls, the running
   calls finish and return their results to their frames, and the change applies once they are done.
3. **Given** a change that waits, **When** the user chooses to end now, **Then** the running calls end with `cancelled`
   and the change applies at once.
4. **Given** the question, **When** the user cancels, **Then** nothing changes and the extension goes on as before.
5. **Given** an extension with nothing running, **When** the user disables, updates or removes it, **Then** no question
   is asked. **Given** a change that is not started by the user, **Then** the calls are ended without a question.

---

### Edge Cases

- A backend returns a result larger than the host allows. The call fails with a typed error and the result is not
  delivered.
- A backend returns something that is not valid JSON, or the payload from the frame is not. Both are typed errors
  and never reach the other side.
- A call arrives while the extension is being updated or removed. Running and waiting calls are cancelled with
  `cancelled`; the new call waits for the change or fails with a typed error. None runs half of each version.
- Many calls arrive at once from one extension. Phase 1 bounds how many run at the same time; the rest wait in the
  bounded queue, and a call the queue cannot take or serve in time fails with `busy`. None is lost silently.
- A frame calls the backend of another extension. It can only call its own: the target is the caller's extension, not
  something the payload names.
- The component is valid on one platform and not on another. Because the same file is used everywhere, this should
  not happen; if the host cannot load it, install or first call fails with the reason.
- A backend calls a host method that has an effect outside the invocation (send a mail, write a file) and the
  invocation is repeated after a permission prompt (FR-023). The host does not undo the effect; the repeat runs the
  backend again from the start. The author rule applies: request what may prompt before the first effect, or make
  effects idempotent.
- A backend starts something that goes on after the invocation (a file watch, a shell session). It belongs to the
  extension, as if the frame had started it. Events and output reach the frame the way they do for a frame-started one;
  the backend is not running and receives nothing.
- The frame that started the invocation closes while the backend runs. The invocation ends with `cancelled` (FR-029),
  whether other frames of the extension remain open or not, and a dialog it showed is withdrawn.
- A database statement a backend sends is refused. The backend sees an error result for that one call and may go on;
  what the database rules guarantee for a refused statement is unchanged.
- The host's default limits are lower than what an extension's request asks for. The request is recorded and the
  defaults apply.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: An extension bundle MUST be able to include one backend, a WebAssembly component, declared by a
  `backend` block in the manifest.
- **FR-002**: The `backend` block MUST name the component's path in the bundle, the version of the host interface it
  was built for, and MAY state the resources it would like. Unknown fields in the block MUST be refused, as
  elsewhere in the manifest.
- **FR-003**: At install, haex-vault MUST refuse an extension whose backend declaration is malformed, whose component
  file is missing or not a valid component, or whose interface version it does not support, and the refusal MUST say
  which of these it is.
- **FR-004**: The bundle signature MUST cover the component the same way it covers every other file. The component
  MUST be verified before install and before every start, and a changed component MUST be refused. A start is the
  first use of the component in a process: after a process start, an update, or a disable and enable. A component
  that is compiled in the running process stays what it was verified as; a call after that need not verify it again.
- **FR-005**: The frame of an extension MUST be able to call its own backend by name with a JSON payload, and receive
  a JSON result or a typed error. The target MUST be the calling extension, never something the payload selects.
- **FR-006**: Every invocation MUST start from a fresh instance of the component. Nothing in the component's memory
  MUST survive from one invocation to the next.
- **FR-007**: The backend MUST expose one entry point the host calls with an invocation (in this phase always a call
  from the frame) and which returns a result or an error.
- **FR-008**: The backend MUST be able to call the host through one generic function that takes a method name and a
  JSON parameter string and returns a JSON result or an error.
- **FR-009**: That function MUST go through the same deny-by-default dispatch as the frontend bridge. Every method the
  frame may call MUST be available to a backend with the same behaviour, the same checks and the same prompts, with
  the single exception of FR-024. A method not in the dispatch table MUST be refused, and no method MUST exist for
  backends that does not exist for frames.
- **FR-010**: Methods that show something to the user or act on the frame (dialogs, pickers, notifications, header,
  tab attention, events) MUST be available to a backend and MUST act on the frame that started the invocation, as if
  that frame had called them. If that frame is no longer open, such a call MUST fail with a typed error and MUST NOT
  show anything. While such a call waits for the user's answer (a dialog, a picker), the invocation's wall-clock
  bound of FR-014 does not run. The wait has its own, larger bound (FR-028) and ends at once on the conditions of
  FR-026 and FR-027.
- **FR-011**: Every request from a backend MUST be checked against the confirmed manifest grants of its extension,
  with the same checks as a request from its frame, including the two-layer check on database statements. A backend
  MUST NOT have any right its extension does not have.
- **FR-012**: A request from a backend that needs a permission the manifest did not declare MUST ask the user, as the
  same request from the frame does, including the choice to remember the answer. The prompt MUST be the same dialog, MUST
  name the extension that asks and the permission it asks for, and MUST NOT differ by whether the frame or the
  backend asked. An explicit denial MUST refuse the request and be recorded
  in the extension's log.
- **FR-013**: The identity of the caller in every host request MUST be taken from the invocation the host started,
  never from anything the backend sends.
- **FR-014**: Every invocation MUST be bounded in wall-clock time, CPU use and memory. When a bound is exceeded the
  invocation MUST end, and the caller MUST receive an error that names which bound it was. The one exception: when a host
  call of the invocation was refused or raised a permission prompt before the bound was met, the caller receives that
  error (research R7), and the bound shows itself when the caller repeats after the answer. Time spent waiting for the
  user stands outside the bound (FR-028).
- **FR-015**: In this phase the bounds MUST be fixed host-side defaults. A resource request in the manifest MUST be
  validated and recorded, and MUST NOT raise any bound.
- **FR-016**: A failure inside a backend (a returned error, a crash, an exceeded bound) MUST NOT stop haex-vault, the
  extension's frame, or any other extension, and MUST release what the invocation held.
- **FR-017**: A call from a frame MUST end in exactly one of: a result, or a typed error with one of these classes:
  no backend, timeout, out of CPU, out of memory, permission denied, backend failure, invalid payload or result,
  result too large, busy, cancelled.
- **FR-018**: The number of invocations that run at the same time MUST be bounded, device-wide and per extension.
  An invocation over the bound MUST wait in a short bounded queue, and the time it waits MUST count against the same
  wall-clock bound as its run. An invocation that is not served in time, or that finds the queue full, MUST fail with
  the error class `busy`. No invocation MUST be dropped silently.
- **FR-019**: A result or payload larger than a fixed limit MUST be refused with a typed error.
- **FR-020**: When an extension is updated, disabled or removed, every running and waiting invocation of its backend MUST be
  cancelled and fail with the error class `cancelled`. The new version MUST apply, or the backend MUST become
  unavailable, only after that. A call that arrives meanwhile MUST wait for the change or fail with a typed error,
  and MUST NOT run a mixture of old and new. Unless the user chose to wait (FR-033), a host call that is short and local (a database, key-value, file or
  password operation) and already running MUST finish before the change applies, so a write that was in flight lands
  before it and none follows. A host call that waits on an outside party or the user MUST be cancelled and its result
  dropped, and anything it registered with the extension after the change applied MUST end.
- **FR-021**: The host MUST record each refusal and each failed invocation in the extension's log, with the class of
  the error.
- **FR-022**: The vault owner MUST NOT need to do anything for an extension whose manifest has no `backend` block;
  such an extension MUST behave exactly as today, including that closing its last frame ends everything it runs
  without a question.
- **FR-023**: An invocation MUST NOT wait for the user's answer to a prompt. A request that needs a prompt raises it and
  returns the prompt-required error to the backend; if the invocation ends in an error, the caller receives that error
  and repeats the call after the answer, as a new invocation. No limit of an invocation runs for the time the user
  takes. If the extension's frame is closed while the prompt is open, the prompt MUST be withdrawn.
- **FR-024**: A backend MUST NOT be able to start an invocation of any backend, its own included. The call from the
  frame (`backend.call`) MUST NOT be available through the host function. It is the only method of the dispatch table
  that the frame has and the backend lacks.
- **FR-028**: A host call that waits for the user (a dialog, a picker, a save or open dialog) MUST NOT consume the
  invocation's wall-clock bound or CPU fuel while it waits, and MUST have a separate upper bound for the wait. When
  that bound passes, or the frame closes, the extension is updated, disabled or removed, or the vault is locked or
  closed, the call MUST end with a typed error and a dialog of haex-vault MUST be withdrawn. A picker of the operating
  system cannot be closed by the host: it stays until the user closes it and its answer is dropped. An invocation that waits keeps its
  place among the concurrent invocations (FR-018) and MUST be counted against them.
- **FR-025**: The difference between the methods of the frame and those of a backend MUST be pinned by a test: a method
  added to the dispatch table is available to backends without further action, and the test MUST fail if the list of
  methods a backend lacks grows beyond `backend.call`.
- **FR-026**: Every host method that can block (network, file system, shell, peers, mail, model, anything that waits on
  an outside party) MUST honour the invocation's wall-clock deadline and cancellation. A call that waits for the user is governed by FR-028
  instead. A blocked call MUST end in time, release what it held, and make the invocation end with the class that names the bound or the
  cancellation. The deadline MUST NOT be checked only after the host call returns.
- **FR-027**: Whatever a backend starts through a host method (a shell session, a file watch, a peer lobby, a model
  job, a notification) MUST belong to the extension and MUST end under the same conditions as when the frame starts
  it. In addition, when the user logs out of the vault, locks it or closes it (all three end the session through the same close), every running and waiting invocation
  MUST be cancelled and everything a backend started MUST end, before the vault finishes closing. No invocation and
  nothing it started MUST outlive the vault session.

- **FR-029**: A backend invocation MUST end with the error class `cancelled` when the frame that started it closes,
  whatever the user answers to FR-030, and a dialog of haex-vault it showed MUST be withdrawn.
- **FR-030**: When the user closes the last frame of an extension that has a backend, and that extension has keepable
  activity, haex-vault MUST ask the user to choose between ending the keepable activity, keeping it, and leaving the
  frame open. Keepable activity is shell sessions, file watches not authorized by a frame's chooser, peer lobbies and
  mail watches, whether the frame or its backend started them. A chooser-authorized file watch MUST end with its frame
  and MUST NOT be offered to keep, because its grant ends with that frame. Model jobs deliver their result to the frame
  and keep nothing (spec 055), so in this phase they MUST always end with the frame and MUST NOT trigger the question or be
  offered to keep. Letting a job finish without a frame needs a trigger that hands its result to the backend, which is the
  later phase. It MUST NOT ask when
  there is no keepable activity, when the extension has no backend, when the frame is only reloaded, or when the frame
  ends because the extension is disabled, updated or removed (those end everything, FR-020).
- **FR-031**: Activity the user keeps MUST run without a frame, MUST be listed in one place with its kind, its extension
  and its start time, and the user MUST be able to end each item and all of them. It MUST end when the extension is
  disabled, updated or removed and when the vault session ends (FR-027). A kept activity MUST NOT give the extension any
  right it did not have when the activity started.
- **FR-032**: The choice of FR-030 MUST apply to the whole extension at once, MUST be taken by the user and never by
  the extension, and the question MUST name the extension and the kinds and number of running items.
- **FR-033**: When the user disables, updates or removes an extension whose backend has a call running (a running
  invocation, or a call waiting in a dialog), haex-vault MUST ask the user to choose between waiting for the running calls
  to finish, ending them now, and cancelling the change, and MUST name what else ends with the change. A change the user
  chose to wait for MUST keep new calls out, MUST let the running calls finish with their own results, and MUST apply only
  after they are done; the user MUST still be able to switch from waiting to ending. The question MUST NOT be asked when
  nothing runs, and a change that is not started by the user MUST end the calls without asking (FR-020).

### Key Entities

- **Backend**: the WebAssembly component an extension ships, with the interface version it was built for. One per
  extension.
- **Invocation**: one run of the backend for one request. It has a caller extension, a payload and a result, lives
  for the time of the call, and keeps nothing afterwards.
- **Limits**: the wall-clock, CPU and memory bounds, and the bounds on concurrent invocations, on the waiting queue
  and on payload and result size, that apply to an invocation. Fixed in this phase.
- **Resource request**: what the manifest says the extension would like. Validated and recorded; it changes no limit
  in this phase.
- **Invocation error**: the typed error a caller receives, with one class from FR-017.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: An extension author can ship a backend and call it from the extension's frame, and the first working
  call needs no change to haex-vault itself.
- **SC-002**: A backend that never returns ends within one second of the wall-clock limit at the latest, and the
  vault's interface stays responsive for the whole time. The error is the one of the bound it meets first: a backend
  that waits on the host (requests that take time) always meets the wall clock and ends with a timeout error; one that
  only computes, or loops over very cheap requests, may use up its CPU bound sooner and ends with the CPU error
  (measured: about 7 s of the 10 s on a desktop, research R5).
- **SC-003**: A test backend gets exactly what its extension gets from its frame: not more and not less. In a corpus
  of bypass attempts (methods not offered, core tables, forged identity, `backend.call`), none succeeds. For requests
  the user can grant (a foreign table, an undeclared permission) none succeeds without the user's answer. For every
  method of the dispatch table other than `backend.call`, the same request gives the same outcome when the frame sends
  it and when a backend sends it.
- **SC-004**: After an invocation that failed, timed out or ran out of memory, the next invocation of the same
  extension and of every other extension runs normally.
- **SC-005**: Two consecutive calls to the same backend show no data kept in memory between them, in every test.
- **SC-006**: An extension without a `backend` block installs, starts and runs with no observable difference from
  before this feature.
- **SC-007**: A bundle with a changed component is refused 100 % of the time, at install and at start (FR-004).
- **SC-008**: The same bundle runs on every platform the vault supports for extensions, without a per-platform
  build of the backend. Phase 1 is accepted on desktop; running it on Android is a task of this phase and is checked
  before the phase is closed.
- **SC-009**: Under a burst of calls above the limits, every call ends with a result or a typed error, none is lost,
  and calls of one extension never delay the calls of another beyond the device-wide bound.
- **SC-010**: With a backend invocation blocked in a host call and with a shell session, a file watch and a model job
  started by a backend, logging out or closing the vault ends all of them, and the vault finishes closing within its
  normal limits.
- **SC-011**: A host call that never answers ends with the `timeout` class within one second of the wall-clock limit,
  for every method that can block on an outside party. A call that waits for the user ends at its own wait bound (FR-028).
- **SC-012**: Closing the last tab of an extension with a backend, a running shell and a running file watch asks once;
  after "end" nothing of the extension runs, after "keep" both run and are listed, and ending them from the list or
  closing the vault stops them. In no case does a question appear for an extension without a backend.
- **SC-013**: Disabling an extension whose backend call is running asks once; after "wait" the call returns its result
  and the extension is then disabled, after "end now" the call ends with `cancelled` and the extension is disabled at
  once, after "cancel" nothing has changed. The same holds for update and removal, and no question is asked when nothing
  runs.

## Assumptions

- Phase 1 is accepted on the desktop vault first; the Android vault follows within this phase once the size cost on
  that platform has been measured. iOS is not a target.
- The backend language is the author's choice as long as the result is a component for the supported interface;
  the first-class source language and the author tooling belong to the vault-sdk.
- The fixed defaults are starting values and are tuned during the phase: about 10 seconds of wall-clock time per
  invocation, about 64 MiB of memory, a CPU bound that corresponds to the same order of work, and a small number of
  concurrent invocations (a few per extension, a few more device-wide), with a waiting queue of about 32 calls
  device-wide and 4 per extension. The exact numbers are decided in planning
  and recorded in the plan.
- Payloads and results are limited to a size on the order of a few MiB, so that a call stays a message and not a
  transfer; large data goes through the host's file or storage functions.
- The user is asked about a backend in two ways in this phase: at install, with the permissions the manifest
  declares, and during a call from the frame, when the backend needs one it did not declare. The resource part of the
  permission dialog and the per-device settings arrive with a later phase. Invocations without a frame call
  (background triggers, agent tools without a window) are a later phase. The operator's direction (2026-12-12) for
  them is that a request needing a permission raises the extension's window and the same dialog there, and is not
  silently refused; that phase's own spec decides how. Until then only what the manifest declares or the user
  remembered passes for them.
- The existing dispatch table is reused as it is, and all of it is available to a backend except `backend.call`.
  Planning decides how each method that can block or waits for the user (FR-010, FR-026) meets the invocation's
  bounds; it does not decide which methods a backend gets. No method is added for backends other than `backend.call`
  from the frame.
- The interface version starts at the first one; its name, its versioning rule and how the vault-sdk exposes it are
  decided in planning.
- Background triggers, agent tools without a window, the device pool, per-device configuration, device interfaces
  and native helpers are not part of this feature. A design that this phase makes harder to add them is a defect of
  this phase.
