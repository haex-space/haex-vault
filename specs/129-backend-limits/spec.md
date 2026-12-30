# Feature Specification: Limits of an extension's backend per device

**Feature Branch**: `docs/129-backend-limits`

**Created**: 2026-12-28

**Status**: Draft

**Input**: Issue #1622 in the reduced scope the operator agreed to on 2026-12-28: limits of an extension's backend per
extension and device (run time, memory, computation). The manifest's `backend.resources` says what the extension would
like; the dialog at install shows it, and the user can change it later per device. haex-vault computes a ceiling per
device from its memory, without a setting of its own. There is no configurable device ceiling and no configurable device
pool: at most four backend calls run at a time and the rest wait in a bounded queue, as today.

## Context

Spec 110 gave extensions a backend and fixed its limits in the host: 10 seconds of run time, 64 MiB of memory and a fixed
amount of computation per call, the same for every extension and device. An extension can already write in its manifest
what it would like (`backend.resources`), but the request has no effect. This spec gives it one. It replaces phase 2 of
the [backend design](../../docs/plans/2026-12-04-wasm-backend-design.md) ("Resources") with a smaller version: the
settable device ceiling, the settable pool and the budget for background work are not part of it. The budget belongs to
background triggers (issue #1623).

**Words used here**

- **Request**: what the manifest says the backend would like for one call.
- **Own value**: what the user set for one extension on one device.
- **Ceiling**: the highest memory one call may get on a device, whatever was requested or set. Run time has none.
- **Effective value**: what a call gets in the end.

## Clarifications

### Session 2026-12-28

- Q: Is computation a value of its own that the user sees or sets? → A: No. The computation a call may use grows with its
  effective run time; a computation value in the manifest has no effect.
- Q: How long may one call run at most? → A: There is no fixed ceiling for the run time. The default is 60 seconds. An
  extension that needs more says so in its manifest, the user confirms it at install and can change it per device. The
  range of the setting ends at one hour, so that no value means "without limit". Long-running state, such as a game, is
  not a backend call and stays in the extension's page.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An extension gets what it needs, and the user sees it first (Priority: P1)

A user installs an extension whose backend works on large files and needs more memory than the default. The install dialog
says so next to the permissions. The user confirms, and the backend works.

**Why this priority**: without it, a backend that needs more than the default cannot run at all.

**Independent Test**: install an extension that requests 256 MiB and 30 seconds, and run a call that needs both.

**Acceptance Scenarios**:

1. **Given** an extension that requests more memory and run time than the defaults, **When** the install dialog opens,
   **Then** it shows both requested values in units the user knows (MiB, seconds).
2. **Given** the user confirmed that request, **When** the backend makes a call that needs more than the default but no more
   than the request, **Then** the call succeeds.
3. **Given** an extension with a backend and no request, **When** it is installed, **Then** its calls get the defaults and
   the dialog shows no resource values.
4. **Given** an installed extension, **When** an update requests more than the user confirmed, **Then** the user is asked to
   confirm the higher request before the update takes effect.
5. **Given** an installed extension, **When** an update requests the same or less, **Then** the user is not asked because of
   the request.

---

### User Story 2 - A device protects itself (Priority: P1)

The same vault is open on a workstation and on a phone. An extension requests 2 GiB of memory. On the workstation it gets
them. On the phone it gets what the phone can spare, and the phone stays usable.

**Why this priority**: a request that has an effect and no ceiling would let one extension exhaust a phone.

**Independent Test**: run the same extension on devices with different total memory and compare the effective values.

**Acceptance Scenarios**:

1. **Given** a memory request above the device's ceiling, **When** the backend is called, **Then** the call runs with the ceiling
   and is not refused.
2. **Given** a memory request above the ceiling, **When** the user opens the install dialog or the extension's settings on that
   device, **Then** they see that the extension gets less than it requests, and how much.
3. **Given** the most calls that may run at the same time, each using its full ceiling, **When** they run, **Then** together
   they use no more than half of the device's memory.
4. **Given** a device whose memory cannot be determined, **When** the backend is called, **Then** the defaults apply as the
   ceiling.

---

### User Story 3 - The user changes the limits on a device (Priority: P2)

A user finds that an extension slows their laptop down, or that it stops too early with a large file. They open the
extension's settings and change the memory or the run time for this device.

**Why this priority**: the request and the ceiling already give working values; changing them is for the exceptions.

**Independent Test**: change a value in the settings, make a call and see the new limit; the other device is unchanged.

**Acceptance Scenarios**:

1. **Given** an installed extension with a backend, **When** the user opens its settings, **Then** they see the effective
   values on this device and the range they may choose from.
2. **Given** the user sets a value within the range, **When** the next call starts, **Then** it runs with the new value.
   Calls that already run keep the limits they started with.
3. **Given** the user set a value on one device, **When** the vault syncs, **Then** no other device's effective values change.
4. **Given** the user set a value, **When** they reset it, **Then** the confirmed request applies again, or the default if
   there is none.
5. **Given** the user set a value, **When** the extension is updated, **Then** the user's value stays.
6. **Given** an extension without a backend, **When** the user opens its settings, **Then** no backend limits are shown.

### Edge Cases

- The extension arrives on a device by sync, and nobody confirmed anything there: the request the user confirmed on the
  first device applies, capped by this device's ceiling.
- A stored value is above the ceiling, for example after the vault moved to a smaller device or the memory changed: the
  ceiling applies, and the stored value is kept.
- A stored value cannot be read or is out of range: the default applies, never "unlimited".
- A request is below the default: the extension gets the lower value it asked for.
- A run time request above one hour: the bundle is refused at install, naming the value.
- A long call keeps one of the four places for as long as it runs; other calls wait or end as `busy`. The user sees the
  requested run time before confirming, and a value above the default is marked.
- The vault file is copied to another device: the values of the old device do not apply there (ADR-0001).
- The extension is removed: its values go with it, also when its data is kept.
- A development version (developer mode) has no stored values: its request applies, capped by the ceiling.

## Requirements _(mandatory)_

### Functional Requirements

**Request and confirmation**

- **FR-001**: The request in the manifest MUST take effect once the user confirmed it. It replaces the rule of spec 110
  (FR-015) that a request has no effect.
- **FR-002**: The dialog that confirms an install MUST show the requested values next to the permissions, in seconds and
  MiB, and MUST say when this device gives less.
- **FR-003**: An update that raises a requested value above the confirmed one MUST be confirmed again before it takes
  effect. An update that does not raise any value MUST NOT ask because of the request.
- **FR-004**: The confirmed request MUST apply on every device of the vault, capped on each by that device's ceiling.

**Effective values**

- **FR-005**: The effective value of a call MUST be the user's own value on this device; without one the confirmed request;
  without one the default. It MUST NOT exceed the device's ceiling.
- **FR-006**: A request or an own value above the ceiling MUST be reduced to the ceiling and MUST NOT refuse the call.
- **FR-007**: The defaults MUST be 60 seconds of run time (spec 110 had 10) and 64 MiB of memory per call (unchanged).
- **FR-008**: The effective values MUST be fixed when a call starts. A change applies to calls that start after it.
- **FR-009**: A missing, unreadable or invalid stored value MUST lead to the default, never to a call without a limit.

**Ceiling**

- **FR-010**: The memory ceiling per call MUST be computed from the device's total memory, so that the most calls that may
  run at the same time use at most half of it together. The one background run of spec 132 is not counted and comes on top. It MUST NOT be lower than the default, and it is the default when
  the total cannot be determined.
- **FR-011**: The run time MUST have no device ceiling. Its allowed range is 1 second to 1 hour for a request and for an own
  value. A request above the range MUST be refused when the bundle is installed.
- **FR-012**: The memory ceiling MUST NOT be settable. The number of calls that run at the same time and the bounds of the queue
  MUST stay as in spec 110.

**Computation**

- **FR-013**: The computation a call may use MUST grow with its effective run time, so that a longer run time is usable by a
  backend that computes all the time. It MUST NOT be shown or settable, and a computation value in the manifest
  (`backend.resources.fuel`) MUST stay accepted and have no effect.

**Settings**

- **FR-014**: The settings of an extension with a backend MUST show the effective run time and memory on this device and
  the allowed range, and MUST let the user change and reset each of them.
- **FR-015**: A value outside the range MUST be refused with the reason, and the stored value MUST stay.
- **FR-016**: Own values MUST belong to one extension and one device, and MUST sync with the vault without affecting
  another device.

**Protection**

- **FR-017**: Neither an extension's page nor its backend may change a limit, a confirmed request or a ceiling.
- **FR-018**: When a call ends because of a limit, the extension's log MUST name the limit and its effective value.

### Key Entities

- **Request**: run time and memory the manifest states, each optional.
- **Confirmed request**: the request the user agreed to at install or update; one per extension in the vault.
- **Own value**: run time or memory the user set; one per extension and device.
- **Ceiling**: computed from the device, not stored.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A backend that needs 256 MiB and 30 seconds completes on a device with 16 GiB of memory after an install
  with no step beyond the confirmation.
- **SC-002**: On every device, the most calls that may run at the same time, each at its ceiling, use at most half of the
  device's total memory, except where the default itself is higher. Run time has no such bound.
- **SC-003**: A changed limit applies to the next call without a restart of the extension or of haex-vault.
- **SC-004**: In a test that tries every way an extension has to call haex-vault, none changes a limit.
- **SC-005**: Extensions that request nothing behave as before this feature, except that the default run time, and with it
  the computation a call may use, is that of FR-007.

## Assumptions

- The user is the operator of the vault; there is no second role that sets limits.
- Extensions without a backend are not affected. The limits of their database and network calls (spec 017) stay
  vault-wide and are not changed here.
- Four calls at a time, two of them per extension, are enough, also with long calls. If they are not, the number is a later change.
- Time a call spends waiting for the user does not count, as in spec 110 (FR-028).
- There are no users with stored data that would need a conversion.

## Out of Scope

- A device ceiling or pool the user can set.
- A budget for background work over a time window, and background triggers themselves (issue #1623).
- A backend that lives on between calls (a game, a server). It would be a different model than the stateless call.
- Limits for model jobs, shells and other work a backend starts through haex-vault.
- Changing the limits of one device from another device.
