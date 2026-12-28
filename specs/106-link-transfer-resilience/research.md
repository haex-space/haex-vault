# Research: Linking shows what it does, and survives a standby

Each entry: decision, why, what else was weighed. Code references are to the tree at `origin/main` of 2026-12-02.

## R1. How the path of a connection is read, for every iroh connection

**Decision**: one `ConnectionRegistry` for the whole app, fed by one iroh `EndpointHooks` implementation
(`after_handshake`, called by iroh for every incoming **and** outgoing connection of an endpoint, with the remote id
and the ALPN). The app builds exactly two endpoints (`sync/endpoint.rs:200`, the node with the sync, file-access and
extension-channel ALPNs; `sync/link/join_task.rs:426`, the new device's link endpoint); both install the same hook, so
no feature reads a path itself. For each connection the hook records `(remote id, ALPN, selected path)`, takes the
snapshot with `Connection::paths()`, and keeps it current with `Connection::path_events()`, a stream that does not
borrow the connection (the hook must not keep a strong `Connection`, which would stop close-on-drop). The task ends with
the stream when the connection closes and removes its entry. The registry offers `entries_of(remote id)` (one entry per
open connection to that device, with its purpose from the ALPN) and a change notification, and the interface reads
both through one command and one event (contracts/tauri-commands.md).

The same code replaces two readings that exist today: `path_kinds()` in `sync/endpoint.rs` (a log string) and
`PeerClient::route()` in `files/peer/client.rs` (relay or direct with the rtt, for the file sync's run log through
`LinkRoute`). Both are rewritten to ask the registry, so there is one place that knows what "relay" and "direct" mean.

**Classification**: the registry keeps the _selected_ path (`Path::is_selected`). `Path::remote_addr()` is a `TransportAddr`: `Ip(SocketAddr)`
or `Relay(RelayUrl)`. The classification is a pure function:

| Selected path                                                                                   | `ConnectionPath` |
| ----------------------------------------------------------------------------------------------- | ---------------- |
| none yet (stream not started or no path selected)                                               | `none`           |
| `Relay(url)`                                                                                    | `relay { host }` |
| `Ip(addr)` with IPv4 private / link-local / loopback, IPv6 unique-local / link-local / loopback | `local`          |
| `Ip(addr)` otherwise                                                                            | `internet`       |

The relay's `host` is the URL's host name, nothing else (no path, no query, no key). An IP is never carried in the
status (FR-007): the classification happens in Rust and only the class goes to the interface.

**Why**: `paths_stream` yields a snapshot at once and on every change of the open or selected paths, so the info follows
a relay-to-direct move without polling (FR-006). It needs no new dependency.

**Weighed**: a watcher per feature (the link, then sync, then files: three copies of the same stream handling, and a
fourth for the next ALPN; rejected by the operator and by the one-implementation rule); polling `paths()` once a second (simpler, but a gap of up to a second and a timer per link); reading the
local interface list to decide "same network" (more precise for a public IPv6 address on a LAN, but platform code on
four OSes; a public-address path on a LAN is rare, and the class is _internet_ then, which is still true: the address
is routable). **Known limit, recorded**: two devices on one LAN that talk over global IPv6 show as _internet_.

## R2. Why the transfer is slow on one network: measure first

**Decision**: stage B adds the measurement; stage C acts on it. Nothing is guessed into the plan. The log (spec 098
diagnostic log, no key material) gets, per link and side:

- time from dial to first page; the path at that time and the time until the path first became `local` or `internet`
  (or "never");
- bytes and pages received, time spent waiting for the next frame, time spent applying pages (`Inbox::receive`,
  summed), so a slow network and a slow disk or CPU are told apart;
- when the path is still a relay 5 s after connect: the number of direct addresses the meeting carried, whether the
  endpoint was bound to one address only (`app_bind_addr`), and relay mode (FR-009).

**Hypotheses the measurement separates** (from reading the code, not tested):

1. The path stays a relay: the new device's link endpoint is built from `presets::Minimal` (`join_task.rs`, `bind`),
   which may not include local-network discovery, and the host dials the address of a Nostr meeting that carries the
   addresses the new device knew at that moment.
2. The new device applies each page in its own write transaction, one page at a time (`join.rs`), while the host
   writes pages back to back; on a phone the apply time, not the network, may bound the speed.
3. The pages are small, so the per-page cost dominates (page size is `Change::wire_size`-bounded; the frame limit is
   4 MiB).
4. The main device waits for the new device's `Applied` after every page (stage A2, FR-019): network and apply never
   overlap, so a page costs transfer time plus apply time plus one round trip. Before A2 the host wrote pages back to
   back and only the connection's flow control held it. The log line tells it apart from the apply-bound case: a
   large `waited` on the new device with a small `worked` is the network or the round trip; a large `worked` is the
   apply.

**Why**: story 4 is the operator's actual complaint, and a plan that picks one of three plausible causes would fix a
cause it has not seen. The measurement code is small and stays as diagnostics.

**Outcome of stage C** goes back into this file as R2a with the figures, and fixes SC-004's MB/s.

## R2a. The measurement (2026-12-15): the app was not allowed to use the local network

**Setup**: a desktop (main device, dev build) and an Android 17 phone (Pixel, API 37, release build 3.2.2, the new
device) on one Wi-Fi (same /24), `ufw` active on the desktop. The desktop offered 11 direct addresses (10 private IPv4,
nine of them Docker bridges, and 1 public IPv4), the phone 5 (2 private IPv4, 1 public IPv4, 2 public IPv6).

**What was seen before the fix** (the log lines of stage B plus two added for this: the classes of the offered
addresses, and the connection's NAT-traversal counters 5, 15, 40 and 90 s after the start):

- The path stayed `relay` for the whole connection, in every attempt (over 90 s). The public n0 iroh-Relay rate-limited
  the endpoint. A vault of 22.2 MB went over in 6 pages in 236.8 s, the first page after 29.2 s, then the connection was
  lost; a second attempt moved 4.1 MB in 52 s.
- Counters of the desktop after 90 s: its 11 addresses sent, 5 received from the phone, 405 probes
  (`path_challenge`) sent, 0 answered (`path_response`), 0 probes received from the phone; the phone also ignored the
  requests (`reach_out`) to probe the desktop.
- On the phone, `/proc/net/udp` showed the app's IPv4 socket with a `drops` counter that rose with every datagram from
  the desktop: a burst of 100 test datagrams raised it by exactly 100, the idle rate was about 1 per second. The same
  counter of the IPv6 socket stayed 0. `RcvbufErrors` and `InCsumErrors` of the phone were 0. A datagram sent from the
  desktop to a socket of the phone's shell user arrived 3 times of 3.

**Ruled out**: hypothesis 1 of R2 (no local address offered: 5 were, with the Wi-Fi one among them); the desktop's
firewall (no `UFW BLOCK` line for a packet from the phone); routing on the phone (the app's route to the desktop is
`wlan0`); isolation of clients in the router (ping and the datagram test pass); a flood of Docker candidates (iroh holds
up to 32 per side and probes every one). Hypotheses 2 to 4 are about the speed on a direct path and could not be
tested before a direct path existed.

**Cause**: the app does not declare `android.permission.ACCESS_LOCAL_NETWORK`. Android 17 enforces it for an app that
targets API 37 and drops the app's local network traffic at the socket. The relay, which runs over the internet,
is not affected, which is why the link worked, slowly.

**Check of the cause**: a debug build with the permission declared, installed beside the release app under another
package name and granted with `pm grant`, linked with the same desktop: `link path opened after 0.1 s: private IPv4`,
the connection "now runs on Local", `path_response` 5 of 5 (probes 65 sent, 5 received).

**Consequence**: Story 4's cause on Android 17 is this permission, not the transfer code: FR-020 to FR-024 and stage C2.
SC-004's target in MB/s is still open; it is measured on a direct path after the fix (T099).

**After the fix (2026-12-25, T099)**: same desktop and phone model (Pixel 11, Android 17, API 37), debug builds of both, one
Wi-Fi. A vault of 41.6 MB, freshly installed app, permission allowed in the sheet and the dialog: 12.3 s and 11.4 s in two
runs (3.4 and 3.6 MB/s over the whole link), the path `local` from the first moment. With the permission refused for good
the link started through the iroh-Relay and its first page took 58.8 s; allowed in the settings during that transfer, the
path turned to `local` by itself 13 s later and the remaining data followed in 16 s.

## R3. Size and speed on the screen

**Decision**: the amount is `done` and `total` of `LinkProgress`, in decimal MB (the unit `formatSpeed` already uses),
shown as `"212 of 480 MB"`; below 1 MB it shows kB. Speed is `useTransferSpeed(() => done)` and `formatSpeed`
unchanged. The host announces progress when the whole percent changes or `done` moved by at least 1 MB
(`Shared::transferred`). The speed window is 20 seconds so that consecutive 1 MB samples remain available at about
100 kB/s (one sample every 10 seconds), while stale speed still disappears after a bounded pause.

**Why**: the speed logic is the file sync's, by the operator's request and the one-implementation rule. The new
device already reports every page.

**Weighed**: a time estimate ("2 min left"): not asked, and an estimate from a four-second window is jumpy; left out.

## R4. How the new device finds the main device again

**Decision**: the new device **dials** the main device, with the address it remembers: the endpoint id of the host
(known from the first exchange, it is the connection's remote id), the direct addresses and relay URL of the path that
worked, and the iroh-Relays of its `JoinConfig` (from the link text of spec 085 when it carried servers, the built-in
ones otherwise). The main device accepts on a second ALPN, `haex-link-resume/2`, registered with the node's other
protocol handlers (`endpoint_protocols.rs`).

**Why**: the first meeting used the Nostr rendezvous of the code, and the code is used up and short-lived (10 minutes).
Keeping a rendezvous subscription on the main device for 24 hours per paused link would be a long-lived listener per
link; a handler on the endpoint that already runs costs nothing while idle. A dial through a home relay and direct
addresses is what spec 105 made reliable.

**Weighed**: (a) the host re-opens the code's rendezvous and dials the new device, as today. It keeps the dial
direction, but needs a Nostr subscription per paused link for the retention time and the new device must publish
meetings again. (b) Plain sync after the list is installed (research R20 of spec 024): the new device has no device
list and no keys before the `Transfer` message, so it cannot sync yet.

**Limit, recorded**: a host that changed its relay lists while the link is paused and a new device that only knows
the old ones may not meet; spec 105's list-based dialing does not help a device that has no list. The new device
retries with every relay it knows; if it fails, the person sees "the other device cannot be reached" (a standing state,
retried) and can cancel.

## R5. The protocol version

**Decision**: no new protocol version and no negotiation. `haex-link/1` is changed in place: `Plan` also carries the
`link_id` (so the new device can store its resume record at the start of the transfer), and the new device acknowledges
every stored page with a new `Applied` message (R12), appended at the end of `LinkMessage`.

**Why**: there are no users yet and so no old vaults and no old builds to stay compatible with (operator, 2026-12-02).
A second ALPN, a `Version` carried through `host::run` and `join::run`, and a second plan message would be code for
a compatibility nobody needs.

**For later**: once there are installed devices, a change of the protocol can be introduced without a failed dial:
iroh 1.3 lets a dialing endpoint offer several ALPNs in one handshake (`ConnectOptions::with_additional_alpns`), the
accepting endpoint settles on one it supports, and both sides read the result from `Connection::alpn()` (iroh's own test
`protocol.rs` shows it; it is not exercised in this repository). Then the new device would list the newer ALPN first
and the main device would offer both.

**Weighed**: `haex-link/2` with a fallback to `/1` (dropped: nothing to be compatible with); appending a variant only
and keeping `Plan { total }` (the link id would then have to come from a later message than the break can precede).

## R6. What "continue" asks the main device for, and why a repeated page is safe

**Decision**: the continuing new device sends the **vector** of what its vault holds (the same `Vector` the sync
protocol uses to ask for a pull); the main device runs `serve_pull(&replica, &vector)` and sends `Plan { total }` for
the rest, the pages, the `Transfer` message and waits for `Done`, exactly as in the first exchange. Both sides persist
cumulative completed bytes (`done` on the new device, `plan_done` on the main device). On continue, start with that
completed count and set `total = max(previous_total, completed + total_remaining)`. Each sent or applied page advances
`done`; if host data grew while paused, the total grows by the same amount while completed progress is preserved.
Thus `0 <= done <= total` and progress never decreases across attempts.

**Why**: the first exchange uses `serve_pull(&replica, &Vector::new())`, so a non-empty vector is the existing,
tested path. Pages are applied by the sync inbox, which is idempotent for changes it already holds (verified in stage
D by a test that sends a page twice and compares the stored rows, not assumed).

**Weighed**: counting pages and resuming at page N (breaks when the main device's data changed between the two
connections: page boundaries move); a byte offset (the same).

## R7. Where the new device keeps what it needs, and the restart

**Decision**: in the encrypted partly filled vault, a table `link_join_resume_no_sync` holds the host's endpoint
id, the address to dial, the link id, the **session secret**, the total, cumulative completed bytes and the retention
start, and the servers chosen for the join: after a restart the join binds with them again (iroh-Relays switched off stay
off, own ones are used). A record written by an older version holds no servers and uses the built-in ones. The secret is
key material, so it never leaves the encrypted database. Beside the vault a marker file
`<vault>.paused` (empty) replaces
the `.pending` marker while a link is paused, so the start-up cleanup (which cannot open the database) does not
remove the vault; the marker's modification time preserves the transfer's start time, so cleanup removes a `.paused`
vault when 24 hours have elapsed since the first plan. The marker is set as soon as the record is stored after the host's plan, not only when a
break is noticed: an app that the system ends or the person swipes away mid-transfer gets no chance to react, so the
vault must already be marked when that happens. A running link's own vault carries it too, which is why
`link_paused_vaults` lists nothing while a join runs. To continue after a restart the person types the vault's
passphrase (the one they chose when linking); the app then opens the vault, reads the record and runs the same resume.

**Why**: the vault is encrypted with that passphrase, so there is no way to open it without the person (and none
should be added). This is why stage E is separate: stages A to D already give the standby case (the process stays
alive; the open vault stays in the running link).

**Weighed**: keeping the passphrase in memory or in the keystore across a restart (a new secret store for a rare
case, and the operator's rule that credentials live in the password manager); not supporting a restart (FR-015
asks for it).

## R8. When a pause ends, and what "unreachable" looks like

**Decision**: the new device treats a connection as lost when the stream errors, the connection closes, or no frame
arrives for 20 s (`FRAME_TIMEOUT`), which covers a connection that went dead without a close (a phone that slept).
After that it is `paused` and retries with growing waits (2 s, 5 s, 15 s, then every 30 s), and at once when the app
tells it it is in the foreground again (`link_join_resume_now`, called on the page's `visibilitychange` to `visible`
and on the window's focus). The main device uses the same frame timeout and shows `paused` when it fires.

A dial that **connects** but is closed at once by the main device (unknown link, wrong proof, expired record) counts as
_refused_; three refusals in a row end the pause with "cannot continue" (FR-013). The two causes are not told apart,
on purpose: the main device must not tell a stranger which link ids it knows.

**Why**: backgrounded Android apps have their network stopped, so attempts there just fail and cost nothing; on return
the person should not wait for a back-off timer.

**Weighed**: a notification from the OS lifecycle in Rust (a plugin per platform) instead of the page's visibility
event: more code for the same signal, and the page is always alive when the app is in the foreground.

## R9. Android foreground service (FR-016)

**Decision**: not in this plan's stages A to E. Stage F is optional and starts only after SC-005 was measured on a phone
with stage D: if pause and continue makes a 10-minute standby painless, a service adds a notification, a permission
and Kotlin code for little. If a large vault over a slow link still needs several continues, the service is the
follow-up, and the operator decides then.

**Why**: the operator named pause and continue as needed anyway (iOS), and a service would be Android-only code that
the same feature has to work without.

## R10. Frontend shape and the size of `LinkSheet.vue`

**Decision**: one component, `LinkTransfer.vue`, takes `progress`, `path`, `paused`, `name` and renders the squirrel,
the bar, the percent, the MB line, the speed, the info button and the paused actions; both `LinkSheet.vue` (615 lines,
over the 500-line boundary) and `LinkDeviceView.vue` use it. The info is the shared `ConnectionInfo.vue`, a popover, so it
does not move the layout. The extraction removes the progress markup from `LinkSheet.vue` and is the first step of
bringing it under the boundary; moving its server-settings block out is noted as follow-up, not done here.

**Why**: the two views show the same thing and must read it the same way (FR-008); a copy in each would drift.

## R12. Why the two devices show different progress, and the fix

**Cause (from the code, to be confirmed by T020 and T023 in the two-device harness)**: the main device adds a page to `done` and
reports it when `write_value` returns (`link/host.rs`, page loop). `write_value` only puts the bytes into the QUIC stream's
send buffer; it does not wait for the other side. The new device adds a page to `done` and reports it after it has applied
the page (`link/join.rs`, `Inbox::receive` inside `spawn_blocking`). So the main device leads by what is in flight plus
the apply time of the last pages, and since a page is up to 4 MB (`PAGE_BUDGET`), both move in steps of that size.

**Decision**: the new device sends `Applied { done, page_done }` (new device to main device) after storing a page. Each
progress value advances by at most one page and waits for a matching `AppliedAck { done }` from the main device before
the new device reports another value. The final value for a page lets the host send the next page. This also covers a
large transaction that only becomes storable after several pages: progress advances in one-page steps even though
the receiver applied the transaction at once. Without this backpressure, a fast receiver can apply several buffered
pages before the reader updates the main device, putting the two displays more than one page apart. After the transfer
record, the reader returns `Done` to the existing logic. The speed of the main device follows from confirmed progress,
so it tracks the new device's stored state rather than the send buffer.

**Why**: the acknowledgement is also the right base for a continue (what is stored is what counts), and it bounds how
far the two devices' displayed progress can move apart while the snapshot is sent.

**Weighed**: shrinking the pages (more frames, no fix for the buffer lead); making the new device report the main
device's number (the lead would still be the main device's own); polling the stream's unacknowledged bytes from iroh
(not exposed for the application's stored state, and not the stored progress).

## R11. Why nothing in the host's status changes shape for `paused`

**Decision**: `LinkingStage` gains `paused` (a standing state); the main device derives "paused" from its own records:
every `pending_links_no_sync` row in state `transferring` younger than the retention time with no live connection. The
host's in-memory slot ends when the connection ends (as now); the list of paused links is read from the database, so
it survives a restart of the main device for free, and the retention time already exists (`pending::MAX_AGE_MS`,
24 hours from the link's start).

**Why**: no second state to keep in step with the database.

**Note**: the retention counts from the start of the transfer, not from the break; the spec's "fixed retention time"
holds, and a break after hours leaves less. The assumption in the spec says 24 hours; this note makes its start
point explicit.

## R13. How the app asks for the local network permission

**Decision**: the permission is a runtime permission of the Android plugin `haex-android`, next to `Contacts`: a new
`Permission::LocalNetwork` with its alias, checked and requested through the same `check_permission` and
`request_permission`, so there is one way the app asks for a permission. It is declared in the manifest of the Android
project (`gen/android`, FR-020). A small Rust function `local_network::ensure` answers one of `granted`, `denied`,
`not_required`; "not required" comes from the system when it knows no such permission, never from a version number in
the app (FR-024). The app asks at the first thing that needs the local network, after a sheet in its own words (FR-021):
starting a link on either device, and starting the synchronization of own devices. File access to another device
and extension channels have no prompt of their own: the answer is the same for the whole app, and the info shows the
blocked state (FR-022).

> _Amended by [spec 127](../127-first-start-onboarding/research.md) (R3, R4): the three answers become the states of its
> permission module, which tells a first refusal apart, and after one the app no longer asks by itself. Its onboarding
> page also asks at the first start, with the reason on the page._

**Why**: the person understands the question when they have just started something that needs it; asked at start-up it
is a question about nothing, and a refusal there is the likelier answer. A flag in the app would go stale the moment
the person changes the setting in the system, so the system is asked each time.

**Weighed**: declaring without asking (leaves it ungranted: the symptom stays); asking at the first start (the person
has no reason yet); an own prompt in every feature (several questions for one system answer); a request from the web view
(the plugin already has the way, and the answer is needed in Rust before a link dials).

**Amended 2026-12-25 (implementation)**: the state has a fourth value, `undecided`, because "refused for good" must not
show the sheet again (FR-021) while both block the traffic (the log's word is `denied` for both). There is no `ensure`
in Rust: the interface asks, in `useDeviceLink` (every way a person starts a link) and in the workspace when the vault
has another device. The synchronization itself starts with the vault, before that question; whether its open
connections move to a direct path right after the grant is part of M7.

**To verify on the phone in the first task**: the exact dialog of Android 17 for this permission, whether it belongs to a
group with another one the app already uses, what "refused for good" looks like to the plugin (so FR-021 does not ask
again), and whether a path moves to direct by itself after a grant in the system settings (scenario 6, M7).

**Verified on the phone (2026-12-25, T089, Android 17)**: the system asks "Allow HaexVault to find, connect to, and determine
the relative position of nearby devices?" (shown in German), with "Allow" and "Don't allow"; the settings list it under
"Nearby devices", a group the app uses nothing else of. After the first "Don't allow" the plugin reports `undecided` and the
system asks a second time; after the second it reports `denied`, a request returns at once and shows nothing. A grant in
the settings does not end the app: a running link turned to `local` 13 s later, a running synchronization within 2 s of
the answer in the dialog. Tauri keeps the refusal for good in its own preferences, so only a grant or clearing the app's
data ends it.
