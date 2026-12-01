# Research: Own devices keep finding each other when a relay list changes

Decisions for [plan.md](plan.md). Each one names what was read in the code and what was rejected. Measurements are in
[`evidence/relay-dial/README.md`](evidence/relay-dial/README.md) (cases S1 to S11, iroh 1.3.0, loopback). Spec 024
(own-device sync) is the baseline: its FR-007, FR-008, FR-010 and research R6, R7 are amended by this feature.

## What the code does today

Read before deciding, in `src-tauri/src/sync/`:

- `servers.rs` keeps the three lists as vault preferences (`sync.servers.nostr`, `.iroh`, `.disabled`);
  `effective_*_relays()` is "built-in plus added, minus switched off". `ServerConfig::relay_mode()` turns the iroh list
  into the endpoint's `RelayMode`.
- `commands.rs` `sync_servers_set` writes the lists and calls `SyncNode::apply_relays` on the **local** node. A list
  that arrives from another device through sync is written to the preferences by the sync engine and **never applied**
  to the running endpoint. The Nostr relays are read once when the vault is opened (`service.rs` `resolve_deps`,
  `presence_loop::run(relay_urls)`); the settings component says as much ("the Nostr-Relays when the vault is opened
  next").
- `mod.rs` `reconnect_missing` walks the **presence table** and dials the stored `endpoint_addr` of each row. A listed
  device that was never heard has no row and is never dialed, although the device list holds its endpoint id.
- `endpoint.rs` `connect_alpn` puts the address into the `MemoryLookup` and calls `Endpoint::connect`.
- `presence.rs` carries one `iroh_relay` and the direct addresses, `list_generation` and a nonce; nothing about the
  relay lists.
- iroh 1.3.0 (`src/endpoint.rs`, `src/net_report.rs`): `Endpoint` exposes `insert_relay`, `remove_relay`, `relay_map`
  and `home_relay_status`. The preferred (home) relay comes out of the net report by latency; there is no call to set
  it.

## R1. The second route is a merged dial address, built at one choke point

**Decision**: `connect_sync` (the sync-protocol dial; `dial_link` is not touched) adds every relay URL the node dials
with (R2) to the address it was given, with `EndpointAddr::with_relay_url`, unless the address names it already.
`reconnect_missing` iterates the **device list** instead of the presence table: a listed device with a stored address
is dialed at that address; one without is dialed at `EndpointAddr::new(endpoint_id)` plus the relays. Nothing changes
on the wire.

**Rationale**: S2, S6 to S9b show that an address with all relays of the list connects, that a stopped or silent
entry costs nothing and that ten entries cost nothing. S4 shows that an endpoint id alone is not enough, so the
relays are what makes a never-heard device reachable. Doing it in `connect_sync` covers the reconnect loop, the
candidate dials and the explicit `connect` of tests with one change.

**Risk and guard**: iroh's own source notes that an endpoint is expected to have one home relay and does not say how it
treats several relay URLs in one address (a TODO in `address_lookup.rs`). The behavior is measured, not documented.
A test pins it (the S9b shape against local relays) so an iroh update that changes it fails CI instead of silently
breaking the second route.

**Alternatives**: one dial per relay (more tasks, more duplicate-connection handling, no gain over S2); filling the
lookup only (the lookup also merges, but `connect` is the place that must not forget); dropping presence and dialing
only by list (not possible, S5 and S10: a list alone misses a peer on a relay it does not hold).

## R2. Which relays a dial uses

**Decision**: the dial relays are the effective iroh relays plus the iroh relays of an active grace record (R6). The
effective set follows the person's switches; the grace relays are the ones removed or switched off recently.

**Rationale**: FR-002 asks for "every enabled relay of the shared list"; FR-003 adds the ones in their grace period.
At most 10 plus 10 URLs, which S8 covers.

**Alternatives**: also the relays named by each peer's presence history (stale by design, S9a); the relay of the
stored address only (what exists today).

## R3. Nostr presence stays, and its content does not change

**Decision**: option A of the spec. Presence keeps carrying the home relay and the direct addresses; the dial merges
them with the list relays. No new field, no protocol or ALPN bump.

**Rationale**: S11 shows that relay plus direct addresses connects on the direct path at once, which only presence can
tell. It also keeps each route a fallback for the other: Nostr list changed, iroh list kept, the list route works;
iroh list changed, Nostr list kept, presence names the new home relay. Only a change of both lists needs the grace
period (R4, R6).

**Alternatives**: dropping presence (loses S11 and the direct addresses); adding relay sets to presence (helps only
devices that already hear each other, which is the case that works anyway); n0 DNS or pkarr address lookup (rejected in
spec 024 R6 for privacy, unchanged).

## R4. The home relay is kept among the old relays by restricting the endpoint's relay map

**Decision**: while a grace record holds iroh relays, the endpoint's relay set is the record's set (the relays before
the change), not the new effective set. New iroh relays are dialed (R2) but not used as a home relay until the grace
period ends. The record only carries the iroh set when an iroh relay was removed, so a change of the Nostr list alone
does not restrict the endpoint.

**Rationale**: S10 (4 of 10 runs failed) says a peer is reachable only at its home relay, and iroh offers no way to
choose it, so what the endpoint is allowed to pick from is the only handle. FR-003 requires the home relay to be one
the peers still try; the old set is exactly what an offline device holds. A person who removed a relay because they
distrust it ends its grace (R6) and the endpoint moves at once.

**Alternatives**: a second endpoint on the new relays (two identities, double sockets, the connection de-duplication in
`register` assumes one); patching iroh to expose a setter (a fork to maintain); accepting S10's failure rate because
presence usually rescues it (then "either route alone is enough", FR-005, would be false during a change of both
lists).

**Guard when the old set is dead**: a person often replaces the iroh list because the old relays are gone or blocked.
Restricting the endpoint to them would leave it without a home relay for up to 30 days. So the follower watches the
endpoint: when it has had no home relay for 60 seconds while restricted, the map widens to the old and the new relays
together until a home relay exists, and goes back to the old set only if the grace period still runs and an old relay
answers again. Presence then names the new home relay, so a peer still connects (R3). The restriction therefore only
holds while an old relay actually works, which is the only case in which it helps a peer on the old list.

**Cost, stated plainly**: a person who adds a relay and removes another sees the new one used for dialing but not yet as
home. This lasts until every device applied the list (usually minutes to days) or 30 days. Settings shows the phase-out
rows, so the state is visible (R11).

## R5. "Applied" is a per-device marker in the synced preferences

**Decision**: each device writes `sync.servers.applied.<device pubkey, hex>` = a hash of the stored lists it runs on
([contracts/preferences.md](contracts/preferences.md)). A device counts as applied when its marker equals the hash of
the current lists. Only the owner writes its key, so there is no write conflict. The grace period ends when every other
**listed** device has applied.

**Rationale**: the spec leaves the signal to the plan. The lists themselves already travel as synced preferences, so a
marker travels the same way, in the same sync session that delivered the list, with no new message. A device that is
offline simply has no new marker yet, which is the right answer.

**Alternatives**: in the presence message (only reaches devices that hear each other over Nostr, which fails exactly
when the lists differ); in the sync handshake (a wire change and a protocol bump for 32 bytes); on the signed device
list (only main devices can sign it; a linked device could not report); counting syncs from the peer (a sync does not
prove the list was applied to the running node, see "What the code does today").

**Mixed versions**: a device without this feature never writes a marker and never keeps grace relays. The grace
period then runs its full 30 days unless the person ends it. This is the conservative direction.

## R6. The grace record

**Decision**: one preference, `sync.servers.grace`: `{ startedMs, endsMs, nostr: [...], iroh: [...] }`. On a change
that removes or switches off a relay of a kind, the lists **before** the change of that kind are stored (merged with
an active record's lists) and the 30 days restart. It ends when: `endsMs` passed, every other listed device applied
(R5), or the person ends it for a relay (the relay leaves the record). A record with no relay left that is not
in the effective set is cleared. 30 days is a constant in `servers_grace.rs`.

**Rationale**: storing the old sets, not only the removed relays, gives R4 the restriction set and R2 the dial set from
one value. Merging with an active record covers a second change before the first one was applied.

**Alternatives**: one entry per removed relay with its own date (more bookkeeping, and R4 needs the surviving old
relays anyway); a setting for the length (the spec calls it a changeable default, a constant is the smallest change,
a preference can follow if the operator wants it).

## R7. One follower applies the relay plan

**Decision**: a new `servers_follow.rs` holds the only code that decides what the node and presence run on. It wakes on
session start, on a local `sync_servers_set` or `sync_servers_end_grace`, on a `preferences` table in the applied sink
(a list that arrived by sync), and on an hourly tick for expiry. Each wake reads the config, the grace record and the
markers, computes the plan (pure function in `servers_grace.rs`), then: applies the iroh relay set through the
existing `SyncNode::apply_relays`, sets the dial relays on the node, sends the Nostr relays to the presence loop, writes
its own marker, and prunes the grace record when it is over. `sync_servers_set` stops calling `apply_relays` itself.

**Rationale**: this closes the gap found in the code (a list received by sync was never applied), and a marker is only
honest if "written" means "applied". One place keeps the three consumers (iroh, Nostr, marker) from drifting.

**Alternatives**: applying inside `sync_servers_set` and again inside the applied sink (two paths, the second forgotten
once); applying only at restart and marking then (the marker would lag until a restart, defeating the early end).

## R8. Nostr relays change at runtime

**Decision**: `presence_loop::run` takes a `watch::Receiver<Vec<String>>` instead of a fixed list. A new
`presence_relays.rs` diffs the old and new set and calls `Client::add_relay`, `Client::remove_relay` and `connect`; the
loop reacts to the receiver like it does to `changed` today (re-subscribe, publish at once). Devices publish to every
relay of the set, grace relays included.

**Rationale**: the person who changes the Nostr list expects it to apply, and the grace period only means something if
the old relays can stay while the new ones come in. The publishing rate per relay is the same as before (one event per
device per minute, spec 024 R7).

**Alternatives**: restarting the presence loop on every change (drops the subscription and the first publish);
keeping "applies when the vault opens next" (then the Nostr half of the marker would be false).

## R9. How it is tested

**Decision**:

- Pure logic (the plan, the hash, the grace merge, expiry, the dial address): unit tests, no network, injected clock.
- The second route: the address a dial uses is tested in Rust without a relay. Everything that needs a relay runs on
  the e2e rig, which starts the real `iroh-relay` program. Tried and rejected on 2026-12-01: the `test-utils` feature of
  `iroh` as a dev dependency for in-process relays. It adds about 430 lines and dozens of crates to `Cargo.lock`
  (`axum`, `clap`, `x509-parser` and others) for a test the rig already covers, and the constitution asks for no new
  dependency where one can be avoided. The evidence crate keeps using it, since it is outside the app's lock file.
- Nostr relay changes: the existing in-process relay (`nostr-sdk` `local-relay`, already a dev dependency).
- User stories 1 to 3 and SC-001/SC-004: the e2e rig (`scripts/e2e`, which already starts a local Nostr relay and an
  iroh relay and drives several devices). New scenario `relay-list-change.test.ts`; its failures name what they saw
  (relay connections per relay, the path kinds, the marker values), because e2e runs on `main` only.
- Real devices: [quickstart.md](quickstart.md), step "Real devices".

**Diagnostics built in**: each new session logs the route that connected (the path kinds, as the experiment's
`kinds()`), and the follower logs the plan it applied and the marker it wrote. The real-device run reads these lines;
they are also the answer to the spec's open question whether Nostr presence could be reduced later.

## R10. The standing hint is computed in the frontend

**Decision**: `src/lib/sync/peersLost.ts` takes the device list, the clock and the time the session started and says
whether to show the hint: another device exists, none of the others with no problem flag is online, and the later of
"their last seen" and "session start" is more than 10 minutes ago. `useSyncDevicesStore` ticks the clock every 30
seconds while it is mounted. The hint sits in the devices view and links to the server settings. No backend change.

**Rationale**: `VaultDevice` already carries `online` and `lastSeen`; a one-process-one-session model (spec 013) makes
the app start a good session start. A freshly opened vault does not show the hint in its first minutes.

**Alternatives**: a backend flag (a second source of truth for something the view can derive); a toast (FR-007 says
standing hint, not a toast).

## R11. What the settings show

**Decision**: a relay that is in the grace record and not in the effective set shows in its list as a read-only row with
the end date and an "end now" button; a relay the person removed from the list is not shown twice. Ending it writes the
record without that relay and applies on this device at once through the follower.

**Alternatives**: one global "end all"; hiding the state and ending automatically (the person who removed a relay out of
distrust must see that it still receives connections).

## R12. What stays out

- **Contacts' cards** (spec 056, 057): the card carries `effective_nostr_relays()` only. A relay the person removed
  should not be advertised to others, and the spec scopes contacts out.
- **Linking** (`link/host_task.rs`, `join_task.rs`): uses the effective lists as today.
- **`RelayMode::Disabled`**: with no iroh relay in use and no grace record, devices reach each other directly only, as
  today.

## Security and privacy notes

- FR-008 holds: a removed relay sees what it saw before (presence metadata and the relayed, encrypted connection), and
  nothing new is sent to it. The new preferences hold relay URLs and a hash of the lists, inside the vault.
- A person who removed a relay because they stopped trusting it must be able to cut it off at once: R11, SC-004.
- The marker hash of one device is visible to the other devices of the vault, which already see the lists.

## Open points for the real-device run

- Whether a device behind a home router reaches a peer through a relay URL taken from the list when the peer is behind
  another NAT, and how long the direct path takes (loopback says 1.5 s).
- Whether Nostr presence is still needed for the first meeting (spec 105 Clarifications). Decided after the run, in a
  follow-up, not here.
