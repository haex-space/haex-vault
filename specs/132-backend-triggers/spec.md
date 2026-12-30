# Feature Specification: Background triggers and agent tools for extension backends

**Feature Branch**: `docs/132-backend-triggers`

**Created**: 2026-12-30

**Status**: Draft

**Input**: Issue #1623, deferred from spec 110 (T062): a backend can be started by a schedule, by an event of the vault and by
an agent's tool call, without a window of its extension.

## Relation to other specs

- [110-wasm-extension-backend](../110-wasm-extension-backend/spec.md): a backend runs only when a frame of its extension
  calls it. This spec adds starts without a frame. The end of the vault session still ends everything (110 FR-027).
- [129-backend-limits](../129-backend-limits/spec.md): the run time and memory limits apply to every run, however it started.
- [018-extension-agent-tools](../018-extension-agent-tools/spec.md): tools are declared in the manifest, confirmed by the
  user and offered to the agent. Today a frame serves them, started hidden when none is open (018 FR-012). This spec lets a
  backend serve them instead.
- [Design of 2026-12-04](../../docs/plans/2026-12-04-wasm-backend-design.md), "Invocation model", "Permissions" and
  "Resources": phase 3.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An agent uses a tool of an extension without a window (Priority: P1)

The user asks the agent for something an extension can do. The extension's backend does it. No frame of the extension is
started, not even a hidden one.

**Why this priority**: tools are confirmed, offered and approved already; only who serves them is new. It works without a
schedule, a budget or a decision about devices.

**Independent Test**: install an extension whose manifest declares a tool served by its backend, let the agent call it with
no window open, and read the result in the chat.

**Acceptance Scenarios**:

1. **Given** an installed extension with a confirmed backend tool, **When** the agent calls it, **Then** the result is in the
   chat and no frame of the extension exists.
2. **Given** the backend asks for something the user has not confirmed, **When** the tool runs, **Then** it is refused without
   a question, the tool call reports the refusal, and the extension's log names what was refused.

### User Story 2 - A backend works on a schedule (Priority: P2)

An extension declares that its backend runs every so often, for example to fetch new entries. The user sees the schedule at
install, confirms it, and can switch it off later.

**Why this priority**: it is the main reason for background work, and it needs the budget and the settings.

**Independent Test**: install an extension with a schedule, keep the vault open without a window of it, and see the runs in
the extension's settings.

**Acceptance Scenarios**:

1. **Given** a confirmed schedule and an open vault, **When** the time has come, **Then** the backend runs and the settings
   show when and how it ended.
2. **Given** a run that is still going, **When** the next one is due, **Then** no second run starts.
3. **Given** the background budget is used up, **When** a run is due, **Then** it is not started, and the settings say why.
4. **Given** the vault was closed over several due times, **When** it is opened, **Then** at most one run makes up for them.
5. **Given** the extension was confirmed on another device, **When** the time has come on this one, **Then** nothing runs until
   the user switches it on here.

### User Story 3 - A backend reacts to an event of the vault (Priority: P3)

**Why this priority**: it saves polling.

**Independent Test**: install an extension subscribed to synced changes of its data, sync a change from a second device, and see one run.

**Acceptance Scenarios**:

1. **Given** a confirmed subscription, **When** the event happens while the vault is open, **Then** the backend runs once with
   the kind of the event.
2. **Given** the event happens many times in a short while, **When** runs are due, **Then** they are joined, not stacked.

### Edge Cases

- The vault is locked, closed or the app ends during a background run: the run is cancelled, nothing is made up later
  beyond the one run of the next opening.
- The extension is disabled, updated or removed: its schedules and subscriptions end at once, running runs as in 110 FR-033
  and FR-020.
- A background run would change what another run is changing: the extension sees what two calls from a frame would see.
- A phone puts the app to sleep: nothing runs while it sleeps; this spec adds no service that keeps it awake.
- A development version (developer mode): tools work as for an installed one; schedules and subscriptions run only while
  the user has switched them on for this project.
- A run fails again and again: it keeps its schedule, and the settings show the failures.

## Requirements _(mandatory)_

### Functional Requirements

**Declaration and consent**

- **FR-001**: The manifest MUST be able to declare a schedule, subscriptions to events, and for each tool that the backend
  serves it. A declaration without a backend, or one that cannot be understood, MUST be refused at install.
- **FR-002**: The install dialog MUST show schedules, subscriptions and backend tools together with the permissions. An
  update that adds one, or makes a schedule more frequent, MUST ask again. One that removes or slows MUST NOT ask.

**Rights**

- **FR-003**: A run started by a schedule, an event or a tool call MUST only get what the user has already confirmed. Anything
  else MUST be refused without any question and written to the extension's log. No dialog of HaexVault may appear for such a run.
- **FR-004**: A tool call of the agent MUST still follow the approval mode of the tool's effect (018 FR-011). The approval
  allows the call, not additional rights of the backend.

**Running**

- **FR-005**: Background runs MUST happen only while the vault is open on the device, MUST end with the vault session and
  MUST NOT keep a locked vault reachable.
- **FR-006**: A schedule MUST NOT be more frequent than once in 15 minutes. A schedule asking for more MUST be refused at
  install.
- **FR-007**: Of one extension, at most one background run MUST be going at a time. Runs that become due meanwhile are
  joined into one.
- **FR-008**: Due times missed while the vault was closed or the device slept MUST lead to at most one run.
- **FR-009**: Background runs MUST NOT delay calls a user is waiting for: they take no place that a frame call or a tool call
  needs.
- **FR-010**: A schedule or subscription MUST run only on devices where it is switched on. Confirming it at install or
  update switches it on for that device only; the user switches further devices on or off in the extension's settings. Tools
  are not bound to this.
- **FR-011**: A subscription MUST be one of two events: the vault was opened on this device; a sync brought changes of the
  extension's own data. Neither needs a permission of its own. Any other event MUST be refused at install.

**Budget**

- **FR-012**: Each extension MUST have a budget of background run time per hour on each device, 120 seconds by default, which
  the user can change. When it is used up, scheduled and event runs MUST be skipped until time is free again. Tool calls do
  not count.

**Control**

- **FR-013**: The extension's settings MUST show its schedules and subscriptions, let the user switch each on or off for this
  device, show the budget and what of it is used, and show the last runs with time, cause and outcome.
- **FR-014**: The list of background activity (110 FR-031) MUST include running background runs, and the user MUST be able
  to end one.
- **FR-015**: A tool served by a backend MUST be offered, matched and shown in the chat like any extension tool (018 FR-005
  to FR-013).

### Key Entities

- **Schedule**: belongs to one extension; how often; confirmed or not; switched on or off per device.
- **Subscription**: an extension's interest in one kind of event.
- **Background budget**: per extension and device, run time per hour.
- **Run record**: per device; extension, cause, start, end, outcome.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: An agent's call of a backend tool with no window open returns its result without any frame being created.
- **SC-002**: No background run, however it was started, leads to a question on screen.
- **SC-003**: With default settings, one extension uses at most 120 seconds of background run time in any hour on a device.
- **SC-004**: After the vault is locked, no run of any extension is still going.
- **SC-005**: The user can see for every extension when its backend last ran without them and why, and can stop it from doing
  so in two steps from the extension's settings.

## Assumptions

- No operating-system service and no wake-up of a closed app. Work while the vault is closed is not part of this spec.
- Model jobs started by a background run are not part of this spec (issue #1625).
- A sync that only brings what the extension's own backend wrote on this device is not a change that starts it again.
- A run record stays on the device and is bounded like the extension's log.
