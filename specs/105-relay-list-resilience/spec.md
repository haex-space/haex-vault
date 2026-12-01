# Feature Specification: Own devices keep finding each other when a relay list changes

**Feature Branch**: `docs/105-relay-list-resilience`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User description (operator, 2026-12-01), translated: if a vault changes its Nostr or iroh relay addresses
while its other devices are offline, nothing syncs any more, because the devices no longer meet and the new list
cannot reach the offline device. The operator wants this solved at the root, not worked around: the devices should
get more than one way to find and reach each other, and changing one relay list must never stop syncing. Amends
spec 024 (FR-007, FR-008, FR-010) and its research R6 and R7. Measurements are in
[`evidence/relay-dial/README.md`](evidence/relay-dial/README.md).

## Background

Devices of one vault learn each other's current iroh address (home relay and direct addresses) from the encrypted
presence messages they publish on Nostr relays (spec 024, R7). To connect, a device needs that address: the
endpoint id alone is not enough. Both relay lists (Nostr and iroh) are vault-wide preferences
(`sync.servers.nostr`, `sync.servers.iroh`, `sync.servers.disabled`) and reach other devices by sync.

So the list is itself carried by the connection it is needed to make. When one device changes its lists while
another is offline, the offline device keeps listening and dialing on the old lists, the changing device uses the
new ones, and no sync can run to deliver the new list. The measurements show where the weak point is:

- A dialer that has the peer's direct addresses as well as its relay, as a presence message provides, connects on the
  direct path at once when those addresses are reachable. Given only relays, an iroh connection starts on a relay and
  moves to a direct path when one opens (measured: direct path within 1.5 s). A device is reachable through a relay
  only at its home relay, so a dialer must name that relay.
- A dialer that tries **every relay of the shared list** at once reaches a peer on any of them, a relay that is
  stopped or silent costs nothing, and ten relays in the list cost no noticeable time. A dialer with one stale
  relay URL fails.
- A list that merely **overlaps** is not enough: the peer sits on one home relay chosen among its own relays, and
  a dial fails when that relay is not among the ones the dialer tries (4 of 10 runs).

## Clarifications

### Session 2026-12-01 (operator)

- Q: Is Nostr only for chat? → A: No. Nostr also carries the presence messages of own devices (spec 024 R7,
  `src-tauri/src/sync/presence.rs`) and the rendezvous of linking. The operator had expected connection data
  to travel only over iroh relays; this spec exists to make that route sufficient, not to remove the other.
- Q: Does Nostr presence stay as the channel for a peer's current iroh address? → A: Yes. List-based dialing is added
  as a second route; presence is not removed. Whether presence could be dropped later is decided after measurements
  on real devices (the plan includes them).
- Q: Does the same problem exist for contacts (other vaults)? → A: In a similar way (spec 056 dials from the
  stored contact card), but it is out of scope here; the card is renewed by its owner.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A relay-list change never cuts off a device that was offline (Priority: P1)

A person changes the relay lists on one device while another device of the same vault is switched off. When the
other device starts again, both find each other without the person doing anything, and the new list arrives.

**Why this priority**: it is the failure that motivated the spec: after it, devices stay apart and the person has
no way to see why.

**Independent Test**: two devices on test relays; stop device B; on device A replace the whole relay list; start
device B with its old list; both connect and B has the new list. Repeat with the Nostr list replaced, the iroh list
replaced, and both replaced.

**Acceptance Scenarios**:

1. **Given** devices A and B are linked and B is offline, **When** A replaces the iroh relay list by other relays and
   B starts, **Then** A and B connect within 60 seconds and B applies the new list.
2. **Given** the same state, **When** A replaces the Nostr relay list instead, **Then** A and B connect within 60
   seconds and B applies the new list.
3. **Given** A removed a relay that B was on, **When** B starts and has no other relay in common with A's new list,
   **Then** B still reaches A through the removed relay, which A keeps in use for the grace period (FR-003).
4. **Given** B is offline longer than the grace period, **When** B starts, **Then** it may not find A; the person is
   told why and how to fix it (FR-007).

---

### User Story 2 - A relay that is down does not slow or block connecting (Priority: P2)

A device tries all relays of the list at once to reach a peer. A relay that refuses connections or does not answer
at all does not delay a connection another relay can make.

**Why this priority**: trying every relay of a list is only acceptable if a bad entry in the list costs nothing.

**Independent Test**: a list with one stopped relay, one that never answers, and the peer's relay; the connection
comes up as fast as without the bad entries.

**Acceptance Scenarios**:

1. **Given** the list holds a stopped relay and the peer's relay, **When** a device dials the peer, **Then** it
   connects without waiting for the stopped relay.
2. **Given** the list holds a relay that never answers, **When** a device dials the peer, **Then** the connection
   time grows by no more than 2 seconds.
3. **Given** the list holds ten relays and the peer is on one of them, **When** a device dials the peer, **Then** it
   connects.

---

### User Story 3 - A removed relay is visibly phased out, and can be ended at once (Priority: P3)

A relay the person removed or switched off stays in use for a while so that offline devices are not lost. The
settings show that, and the person can end it immediately, for example because they stopped trusting that relay.

**Why this priority**: a person who removes a relay they distrust expects it to stop receiving connections; the
grace period must not take that away.

**Independent Test**: remove a relay; its row shows the end date; end it at once; no device connects to it any more.

**Acceptance Scenarios**:

1. **Given** the person removes a relay from a list, **When** they open the server settings, **Then** the relay
   shows as being phased out with the date it ends, and the settings offer ending it now.
2. **Given** the person ends the phase-out, **When** devices reconnect, **Then** none of them uses that relay.
3. **Given** every other listed device has applied the new list, **When** the phase-out has not ended by date,
   **Then** it ends at that moment without the person doing anything.

### Edge Cases

- Both devices change their lists while offline, to sets with nothing in common: they cannot find each other until
  one list is corrected by hand (FR-007). This is the one case this spec does not prevent.
- A relay is reachable from one network but blocked in another (office firewall): the other relays of the list
  still connect.
- Three or more devices: a device that comes back finds any online device of the vault; the new list then reaches
  it from there.
- A vault with one device: nothing changes; it publishes nothing and has no peer to find (spec 024 FR-007).
- The removed relay is one of the built-in relays: built-in relays cannot be removed, only switched off (spec 024
  FR-008); switching one off starts the same phase-out.
- A relay that is phased out is also the only one a device can reach: the device keeps it for as long as it is the
  only way to reach a peer, never longer than the grace period.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: Devices of one vault MUST find and connect to each other after one device changed the Nostr or iroh
  relay list while another was offline, without the person entering an address (amends spec 024 FR-008).
- **FR-002**: A device MUST try to reach a peer through every enabled iroh relay of the shared list at the same
  time, besides any address information the peer announced. A relay that is stopped, slow or silent MUST NOT delay a
  connection that another relay can make.
- **FR-003**: A relay the person removed or switched off, of either kind, MUST stay in use for a grace period: a
  device keeps announcing on it, listening on it and staying reachable through it, so that a device that has not
  yet applied the new list can still find it. During the grace period a device's home relay MUST be one that its
  peers still try. The grace period is 30 days. It ends earlier when every other listed device has applied the new
  list, or when the person ends it.
- **FR-004**: The server settings MUST show a relay in its grace period as being phased out, with the date it ends,
  and MUST offer ending it immediately. Ending it MUST take effect on this device without waiting for another one.
- **FR-005**: Nostr presence MUST stay the channel for a peer's current iroh address (home relay and direct
  addresses). Dialing through the relay list is a second route next to it, not a replacement: a device uses what the
  presence message names and the relays of the list together, and either alone must be enough to connect. Spec 024
  FR-007 stays as it is.
- **FR-006**: A connection made through the relay list MUST move to a direct path when one opens, as every iroh
  connection does today; the change MUST NOT leave devices on the relay when a direct path is possible.
- **FR-007**: A device that finds none of its peers for longer than 10 minutes while its device list names others
  MUST show a standing hint in the devices view (not a toast) saying that the relay lists of the devices may differ
  and pointing to the server settings, where relays can be added by hand.
- **FR-008**: The grace period MUST NOT weaken what a removed relay can learn: it sees the same metadata as before
  (spec 024 R7) and no vault data, because nothing new is sent to it.
- **FR-009**: A device MUST keep retrying to reach an offline peer as before (spec 024 FR-010) and MUST NOT show an
  error toast for a peer it cannot reach.

### Key Entities

- **Relay list**: the vault-wide set of Nostr relays and of iroh relays in use, with the built-in ones and the ones
  the person added, each switched on or off. It reaches every device by sync.
- **Phased-out relay**: a relay removed or switched off that is still in use until an end date or until every other
  listed device has applied the new list. It has a relay address, a kind and an end date.
- **Home relay**: the one iroh relay a device is currently reachable at, chosen among the relays it knows.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: With device B offline while device A replaced a whole relay list (Nostr, iroh, or both), B connects to
  A and applies the new list within 60 seconds of starting, in 10 of 10 runs per case.
- **SC-002**: With B's relays {R2, R4} and A's list {R1, R2, R3} (the case that failed in 4 of 10 runs before), B
  connects to A in 10 of 10 runs during the grace period.
- **SC-003**: A stopped relay and a relay that never answers add no more than 2 seconds to the time a connection
  takes without them.
- **SC-004**: After the person ends a phase-out, no connection to the ended relay is made by any device of the vault
  (checked on the relay's side).
- **SC-005**: A person whose devices cannot find each other for 10 minutes sees the hint and can restore syncing by
  adding a relay in the settings, without touching a file or a command line.

## Assumptions

- Scope is the devices of one vault (spec 024). Contacts and their cards (specs 056, 057) are not changed.
- The 30-day grace period is a default the operator can change; it is long enough for a device that sits unused for
  a month and short enough that a removed relay is eventually gone.
- Evidence comes from one machine with local test relays on loopback. Behavior behind home routers, on mobile
  networks and with the public relays is not measured; the plan MUST include a check on real devices.
- Built-in relays stay non-removable (spec 024 FR-008); the grace period applies to relays the person added and to
  built-in relays the person switched off.
- The relay lists keep syncing as vault-wide preferences; this spec does not move them elsewhere.
- Knowing that another device has applied a new list needs a signal between devices; how it is carried is a
  decision for the plan, not for this spec.
