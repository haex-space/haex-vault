# Feature Specification: Background runs and agent tools for extension backends

**Feature Branch**: `docs/132-backend-triggers`

**Created**: 2026-12-30

**Status**: Draft

**Input**: Issue #1623, deferred from spec 110 (T062): a backend can run in the background and serve an agent's tool call, without
a window of its extension.

## Relation to other specs

- [110-wasm-extension-backend](../110-wasm-extension-backend/spec.md): a backend runs only when a frame of its extension
  calls it. This spec adds runs without a frame. The end of the vault session still ends everything (110 FR-027).
- [129-backend-limits](../129-backend-limits/spec.md): the run time and memory limits apply to every run, however it started.
- [018-extension-agent-tools](../018-extension-agent-tools/spec.md): tools are declared in the manifest, confirmed by the
  user and offered to the agent. Today a frame serves them, started hidden when none is open (018 FR-012). This spec lets a
  backend serve them instead.
- [Design of 2026-12-04](../../docs/plans/2026-12-04-wasm-backend-design.md), "Invocation model" and "Permissions": phase 3.
  This spec does not build the design's schedules in the manifest, event subscriptions or background budget.

## Clarifications

### Session 2026-12-30

- Q: Does an extension name a schedule or events in its manifest? → A: no; it only says that it may run in the background,
  and HaexVault starts it at a fixed interval. The limits of a run bound it; there is no budget over time.
- Q: On which devices does it run in the background? → A: only on devices where it is switched on

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An agent uses a tool of an extension without a window (Priority: P1)

The user asks the agent for something an extension can do. The extension's backend does it. No frame of the extension is
started, not even a hidden one.

**Why this priority**: tools are confirmed, offered and approved already; only who serves them is new. It needs no decision
about devices.

**Independent Test**: install an extension whose manifest declares a tool served by its backend, let the agent call it with
no window open, and read the result in the chat.

**Acceptance Scenarios**:

1. **Given** an installed extension with a confirmed backend tool, **When** the agent calls it, **Then** the result is in the
   chat and no frame of the extension exists.
2. **Given** the backend asks for something the user has not confirmed, **When** the tool runs, **Then** it is refused without
   a question and the extension's log names what was refused; a tool call that cannot finish without it reports an error.

### User Story 2 - A backend runs in the background (Priority: P2)

An extension says it needs to run in the background, for example to fetch new entries. The user sees that at install,
confirms it, and can switch it off per device.

**Why this priority**: it is the second half of the issue and needs the settings.

**Independent Test**: install such an extension, keep the vault open without a window of it, and see the runs in the
extension's settings.

**Acceptance Scenarios**:

1. **Given** background runs switched on, **When** the vault is opened, **Then** the backend runs, and the settings show when
   and how the run ended.
2. **Given** an open vault, **When** 15 minutes have passed since the last run started, **Then** the backend runs again.
3. **Given** a run that is still going, **When** the next one is due, **Then** no second run starts.
4. **Given** the extension was confirmed on another device, **When** the vault is opened on this one, **Then** nothing runs
   until the user switches it on here.
5. **Given** background runs switched off, **When** time passes, **Then** nothing runs.

### Edge Cases

- The vault is locked, closed or the app ends during a background run: the run is cancelled.
- The extension is disabled, updated or removed: its background runs stop at once, running ones as in 110 FR-033 and FR-020.
- A phone puts the app to sleep: nothing runs while it sleeps; after waking, at most one run is due. This spec adds no
  service that keeps the phone awake.
- A development version (developer mode): tools work as for an installed one; background runs only while the user has
  switched them on for this project.
- A run fails again and again: it keeps running at the same interval, and the settings show the failures.
- The user has confirmed a long run time: background runs may then keep the device busy for most of the time. The user can
  switch them off or lower the run time (spec 129).

## Requirements _(mandatory)_

### Functional Requirements

**Declaration and consent**

- **FR-001**: The manifest MUST be able to declare that the backend runs in the background, and for each tool that the backend
  serves it. A declaration without a backend, or one that cannot be understood, MUST be refused at install.
- **FR-002**: The install dialog MUST show both together with the permissions. An update that adds background runs or a
  backend tool MUST ask again. One that removes them MUST NOT ask.

**Rights**

- **FR-003**: A background run or a tool run MUST only get what the user has already confirmed. Anything else MUST be refused
  without any question and written to the extension's log. No dialog of HaexVault may appear for such a run. Only stored
  permissions count: one the user allowed without having it remembered MUST NOT count for such a run.
- **FR-004**: A tool call of the agent MUST still follow the approval mode of the tool's effect (018 FR-011). The approval
  allows the call, not additional rights of the backend.

**Running**

- **FR-005**: Background runs MUST happen only while the vault is open on the device, MUST end with the vault session and
  MUST NOT keep a locked vault reachable.
- **FR-006**: An extension that declares background runs and is switched on MUST be run once after the vault is opened, and again 15 minutes after its last
  background run started.
- **FR-007**: Of one extension, at most one background run MUST be going at a time. Runs that become due meanwhile, or while
  the device slept, MUST lead to at most one run.
- **FR-008**: Background runs MUST NOT delay calls a user is waiting for: they take no place that a frame call or a tool call
  needs. The one background run of the device is therefore outside the count of spec 129: its memory comes on top of the
  half that the counted calls may use.

**Control**

- **FR-009**: Background runs MUST happen only on devices where they are switched on. Installing, or an update that newly declares them,
  switches them on for that device only; on every other device the user switches them on in the extension's settings there. Tools are not
  bound to this.
- **FR-010**: The extension's settings MUST show whether it runs in the background on this device, let the user switch that,
  and show the last runs with time and outcome.
- **FR-011**: The list of background activity (110 FR-031) MUST include running background runs, and the user MUST be able
  to end one.
- **FR-012**: A tool served by a backend MUST be offered, matched and shown in the chat like any extension tool (018 FR-005
  to FR-013).
- **FR-013**: The arguments of a backend tool MUST be checked against its input schema before the component starts;
  arguments that do not fit MUST be answered to the agent as an error without starting it.

### Key Entities

- **Background consent**: per extension; confirmed by the user; switched on or off per device.
- **Run record**: per device; extension, start, end, outcome.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: An agent's call of a backend tool with no window open returns its result without any frame being created.
- **SC-002**: No background run or tool run leads to a question from the backend on screen.
- **SC-003**: One extension starts at most 5 background runs within any hour on a device with the vault open once.
- **SC-004**: After the vault is locked, no run of any extension is still going.
- **SC-005**: The user can see for every extension when its backend last ran in the background, and can switch that off in
  two steps from the extension's settings.

## Assumptions

- No operating-system service and no wake-up of a closed app. Work while the vault is closed is not part of this spec.
- Events of the vault (for example synced changes) can be added later; until then an extension sees changes at its next run.
- Model jobs started by a background run are not part of this spec (issue #1625).
- A run record stays on the device and is bounded like the extension's log.
