# Feature Specification: Linking shows what it does, and survives a standby

**Feature Branch**: `feat/106-link-transfer`

**Created**: 2026-12-02

**Status**: Partly implemented (updated 2026-12-15: the cause of Story 4 was found on a real phone, see Clarifications). Not built: FR-021 to FR-024, the local network permission prompt (T089, T090, T093 to T098; the permission itself is declared, FR-020). Open: manual and closing checks (T013, T024, T043, T072, T079 to T082, T085 to T087, T099, T100) and T048

**Input**: User description (operator, 2026-12-02), translated: linking two vaults needs another round of
improvement. (1) The transfer takes very long, even when both devices are on the same network; the operator wants an
info button that shows how the two vaults are connected, directly or through a relay. (2) Next to the percentage the
operator wants to see how many MB have to be transferred and how fast it goes in MB/s, reusing the logic of the file
sync. (3) The squirrel that gnaws a nut is shown for as long as the transfer runs. (4) As soon as Android goes to
standby, the transfer breaks completely; either the app keeps running in the background, or the transfer is paused and
continued, and the latter is needed for Apple iOS anyway. Builds on spec 024 (linking, protocol `haex-link/1`) and
spec 085 (link by QR code).

## Background

Linking a new device (spec 024) sends the whole vault from a main device to the new installation as a snapshot. Today
the person sees only a percentage on both devices, and:

- Nothing says **how** the two devices are connected. A transfer between two devices on one home network feels as
  slow as one through a server on the internet, and there is no way to tell which of the two it is, or why.
- The percentage has no size or speed next to it, so "47 %" could mean one more minute or one more hour.
- The transfer has no sign of life besides the bar. The squirrel the app uses to say "something is on its way"
  (the loader of the file lists) is not used here.
- The new device keeps the vault it is filling only until the connection ends. When the connection ends before the
  last page, for any reason, the new device deletes the partly filled vault and the person starts again from the
  code. A phone that goes to standby with the screen off is exactly such a reason: Android stops the network of an
  app that is not in the foreground, and iOS does not let an app run in the background at all.

## Clarifications

### Session 2026-12-02 (operator)

- Q: Keep the app running in the background, or pause and continue? → A: Either is acceptable to the operator, and
  pause-and-continue is needed anyway for iOS. So the baseline of this spec is **pause and continue where it
  stopped**; a background service on Android is an optional addition on top, not a replacement (see Assumptions).
- Q: Does the file sync's speed logic apply? → A: Yes, the operator wants the same speed measure the file sync
  shows, so a speed reads the same in both places.
- Q: Is the info only for the new device? → A: No. Both sides show it: the main device's link view and the new
  device's sheet.
- Q: Only while linking, or wherever HaexVault uses an iroh connection? → A: Everywhere (operator): the link, the
  synchronization between the own devices, file access to another device or a contact, and the connections between
  extensions on devices of different vaults. The operator's reasoning: iroh reports the path of every connection
  itself, so the information costs one read per connection and one shared component (the info button with a popover)
  to show it. Chat does not use iroh (Nostr and Blossom) and is not part of this.
- Q: Why does the progress differ between the main device and the new device? → A: The operator sees a delay between
  the two. Reading the code, the main device counts a page as sent when it is handed to the connection, while the new
  device counts it once it is stored, and a page is up to 4 MB. Both devices must show the same progress: the main
  device shows what the new device has stored (FR-019).

### Session 2026-12-15 (operator)

- Q: Why did a link between a desktop and a phone on one Wi-Fi stay on an iroh-Relay and take minutes for 22 MB? → A:
  Measured on the operator's Pixel (Android 17, API 37; the app targets API 37). The system dropped every datagram
  from the desktop before it reached the app (the socket's drop counter rose by exactly the number of datagrams
  sent), and the app sent nothing to the local network. The app did not declare
  `android.permission.ACCESS_LOCAL_NETWORK`, which Android 17 requires of an app that talks to devices on the local
  network. With the permission declared and granted, the very next link was direct on the local network 0.1 s after
  the connection (research R2a). This is the cause behind Story 4 on Android 17, for the link and for everything else
  that reaches another device on the local network (FR-020).
- Q: Does the app ask for it, or does it only declare it? → A: It asks (FR-021): the permission is a runtime
  permission, so a declaration alone leaves it ungranted. Everything keeps working without it, through the
  iroh-Relay (FR-022).
- Q: Is this a fix of this spec? → A: Yes, the operator wants the existing spec 106 adapted, not a new one: it is
  Story 4's cause, found by the measurement this spec planned (research R2, R2a).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - See how far the transfer is, in size and speed (Priority: P1)

While a vault goes over to a new device, both the main device and the new device show, next to the percentage, how
much has been transferred of how much there is in total (for example "212 of 480 MB") and the current speed (for
example "8.3 MB/s"). The squirrel gnaws its nut for as long as the transfer runs and disappears when it is over.

**Why this priority**: it answers the first thing a person asks while waiting ("how long?") and costs nothing in
risk: the numbers already exist on both sides.

**Independent Test**: link a device with a vault of known size; during the transfer read size, total and speed on
both devices, and check that the squirrel is visible until the end and gone after.

**Acceptance Scenarios**:

1. **Given** a transfer in progress, **When** the person looks at either device, **Then** it shows the percentage,
   the amount transferred and the total in MB, and the speed in MB/s, all moving as the transfer moves.
2. **Given** the host has not yet said how much there is, **When** the transfer starts, **Then** the bar is
   indeterminate, no size or speed is shown yet, and none is shown wrongly (no "0 of 0 MB", no "NaN").
3. **Given** a transfer that has stalled, **When** no data arrives for a few seconds, **Then** the speed disappears
   rather than staying at its last value.
4. **Given** a transfer in progress, **When** it is running, **Then** the squirrel animation is shown on both
   devices; **When** the transfer ends (done, failed, cancelled or paused), **Then** the animation is gone.
5. **Given** a person who prefers reduced motion, **When** the transfer runs, **Then** the squirrel is shown on
   its first frame, without the gnawing animation (as the file lists' loader does).
6. **Given** a transfer in progress, **When** the person looks at both devices at the same moment, **Then** their
   percentages differ by at most one percent or one page (about 4 MB), whichever is larger, and the main device never
   shows more than the new device has stored.

---

### User Story 2 - See how two devices are connected, wherever they are (Priority: P1)

Wherever the app shows another device that it is connected to over iroh, there is an info button. It opens a short
explanation of the connection in use right now: **directly** between the two devices (on the same local network, or
across the internet), or **through a relay** (an iroh-Relay), and for a relay which one. When the path changes (a
connection starts through a relay and moves to a direct path, as iroh does), the information follows. It is the same
button and the same popover everywhere. The places are: the progress of linking (main device and new device), the list
of the person's own devices (synchronization), the places of the file manager that are another device or a contact,
and the connections between extensions on devices of different vaults.

**Why this priority**: the operator's transfer is slow even on one network, and nothing says whether the cause is
"it goes around through a relay" or something else. The information is what turns a vague "slow" into a diagnosis,
and it is the first thing to look at before any speed work.

**Independent Test**: link two devices on one network and read the info; link two devices where a direct path is
not possible (the e2e rig can block it) and read the info; then open the info of the same device in the list of own
devices and in the file manager.

**Acceptance Scenarios**:

1. **Given** two devices on the same local network that reach each other directly, **When** the person opens the
   info, **Then** it says "direct" and "local network".
2. **Given** two devices that cannot reach each other directly, **When** the person opens the info, **Then** it says
   "through a relay" and names the relay.
3. **Given** a connection that starts through a relay and then moves to a direct path, **When** the person has the
   info open, **Then** it changes to "direct" without being reopened.
4. **Given** the transfer is not connected yet (searching, waiting for confirmation), **When** the person opens the
   info, **Then** it says that no connection exists yet, rather than showing nothing or a stale answer.
5. **Given** either device, **When** the info is shown, **Then** it appears in the link view of the main device and
   in the sheet of the new device, with the same wording.
6. **Given** a device in the list of own devices that is connected, **When** the person opens the info, **Then** it
   shows the same states and wording as while linking, and when the device has several connections open at once
   (synchronization, file access, extension channel) it shows one line per connection with its purpose, each with
   its own path.
7. **Given** a device or contact that is not connected right now, **When** the person opens the info there, **Then** it
   says that there is no connection at the moment, rather than hiding the button or showing an old answer.
8. **Given** the info, **When** it names a relay or an address, **Then** it never shows key material, and an
   address of a private network is shown as "local network", not as a number.

---

### User Story 3 - A standby no longer throws the transfer away (Priority: P1)

A person starts linking on the phone, puts the phone away, and the screen goes off. The transfer stops, because the
phone stops the app's network. The new device does not delete what it has received. It shows that the transfer is
**paused**, and when the app is in the foreground again (and the main device is reachable) the transfer continues
where it stopped, without a new code and without sending again what the new device already stored.

**Why this priority**: today the person loses the whole transfer, possibly after a long wait, and has to start over.
On a phone this happens on every standby, so it makes linking a large vault close to impossible there. The same
behavior is the only way on iOS, where no app runs in the background.

**Independent Test**: start a link of a large vault, break the connection halfway (kill the connection, or send the
app to the background on a phone), check that the new device kept its progress, then bring the connection back and
check that the transfer ends with the complete vault and the total sent is not much more than the vault's size.

**Acceptance Scenarios**:

1. **Given** a transfer halfway done, **When** the connection ends (standby, network change, the other device
   restarted), **Then** the new device keeps the vault it has filled and shows "paused" with the progress it had,
   instead of "failed".
2. **Given** a paused transfer, **When** the app is in the foreground again and the main device is reachable,
   **Then** the transfer continues by itself, without a new code, and the progress goes on from where it was.
3. **Given** a paused transfer that continues, **When** it ends, **Then** the new vault holds exactly what a
   transfer without a break would have given, and the link completes as before (the main device's list, content
   keys and, for a main device, the vault identity).
4. **Given** a paused transfer, **When** the person chooses to cancel, **Then** the partly filled vault is removed
   and the main device forgets the link.
5. **Given** a paused transfer, **When** the app is closed and opened again, **Then** the transfer is still there
   and can be continued; it is not lost by closing the app.
6. **Given** the main device, **When** the connection to the new device ends mid-transfer, **Then** the link stays
   open on the main device, shown as paused, and it continues when the new device returns, within the time the
   link is kept (FR-014).
7. **Given** a transfer that cannot continue (the link ran out, the main device was removed from the vault, the
   proof of the resume does not match), **When** the new device tries, **Then** it says so and offers to discard
   and start over with a new code; it never continues on a wrong basis.
8. **Given** a phone with the screen off and an Android version that allows it, **When** the transfer is optionally
   kept alive by a foreground service (FR-016), **Then** the person sees that the app keeps running, and the
   transfer does not pause.

---

### User Story 4 - Linking on the same network is as quick as the network allows (Priority: P2)

Two devices on the same home network link at a speed of that network, not of the internet. If the transfer is slow
for a reason other than the path (for example how the pages are applied on the new device), the reason is found
with the new information of Stories 1 and 2 and fixed.

**Why this priority**: the operator's report is "very long, even on one network". Stories 1 and 2 make the cause
visible; this story is the fix once the cause is known, so it cannot be fully specified before the measurement. It
is P2 because the plan starts with the measurement.

**Independent Test**: link two devices on one network with a vault of known size and read the time, the speed and
the path; the target is in the Success Criteria.

**Acceptance Scenarios**:

1. **Given** two devices on the same local network, **When** a link starts, **Then** the transfer is on a direct
   local path within 5 seconds of the connection, and the info says so.
2. **Given** two devices on the same local network, **When** the path stays a relay for longer than 5 seconds,
   **Then** the reason is recorded in the diagnostic log (spec 098), so it can be read without a debugger.
3. **Given** the same pair of devices, **When** a file is sent between them by the file sync and the vault by the
   link, **Then** the link is not much slower than the file sync (SC-004).
4. **Given** an Android 17 phone and a device on the same Wi-Fi, **When** the person starts a link and has not decided
   about the local network yet, **Then** the app explains what it is for and asks; after the person agrees the link
   is on a direct local path within 5 seconds of the connection (SC-008).
5. **Given** the same phone where the person said no, **When** a link runs, **Then** it completes through the
   iroh-Relay, nothing is refused, and the info says that the local network is blocked because of the permission,
   with a way to open the system settings (FR-022).
6. **Given** a link or a sync on the relay because of a missing permission, **When** the person grants it in the system
   settings, **Then** the connection moves to a direct path without a new code (to be checked on a phone, M7).

---

### Edge Cases

- A vault with nothing in it: the total is 0, the bar shows done at once, and no speed is shown.
- A speed that cannot be measured yet (less than half a second of data): nothing is shown, not 0.
- A very small vault that is over before the first speed: no speed is shown at the end.
- The path changes from relay to direct while the info is closed: it shows the current path when opened.
- Both devices lose the connection at once, and only one comes back: the one that came back shows "paused" until
  the other comes back; neither discards.
- The new device runs out of space during the transfer: this is a failure, not a pause; the person gets the message
  and the partly filled vault is removed.
- The app is updated between pause and continue and the two devices no longer speak the same protocol or schema
  version: the transfer cannot continue (Story 3, scenario 7); it is not continued with a mismatch.
- A paused link whose code ran out in the meantime: the code was used up when the new device proved it; the pause
  rests on the session secret of that first exchange (spec 024), not on the code, so the code's expiry does not end it.
- Two different new devices pause on one main device: each link continues on its own record; they do not mix.
- The person starts a second link from the main device while one is paused: the paused one stays until it ends or
  is cancelled; the new code is a different link.
- The standby happens while the main device is the one in standby: the new device shows "paused" and waits; it
  continues when the main device is back.
- The person denies the local network permission: no feature refuses; everything runs through the iroh-Relay, slower
  (FR-022). The app does not ask again by itself right after a denial; the person can still grant it in the system
  settings, from the info or from there.
- The permission is revoked while a transfer runs: the direct path ends; the transfer continues through the relay or
  pauses (FR-010), it never fails because of it.
- Android below 17, a desktop, or any platform without such a permission: nothing is asked and nothing is shown
  about it. iOS has a comparable local network permission; that is part of the iOS checks deferred until an Apple
  licence exists (operator decision, 2026-11-23), recorded here so it is not forgotten.

## Requirements _(mandatory)_

### Functional Requirements

#### Progress in size and speed

- **FR-001**: While a vault goes over, the main device and the new device MUST both show, next to the percentage,
  the amount transferred and the total, in MB (decimal, as the file sync shows sizes), once the total is known.
- **FR-002**: Both devices MUST show the current speed in MB/s (kB/s below 1 MB/s), measured as the file sync
  measures a speed (an average over a short window, absent while it cannot be measured or when data stops
  arriving). The measure MUST be the one the file sync uses, not a second implementation (the operator's rule of one
  implementation per rule).
- **FR-003**: Until the total is known the bar MUST be indeterminate and no size or speed shown.
- **FR-004**: The transfer MUST show the squirrel animation (the loader of the file lists) on both devices for as
  long as data is being transferred, and MUST NOT show it when the transfer is paused, failed, done or cancelled.
  With reduced motion the squirrel MUST be shown without animation.
- **FR-019**: The main device MUST show the progress the new device has confirmed as stored, not the progress it has
  handed to the connection, so both devices show the same percentage within one percent or one page (the size of a page
  is at most about 4 MB). The new device reports what it has stored as it goes, at least after every page, and the
  speed of the main device follows from that confirmed progress. Against a device that cannot confirm (an older
  version) the main device counts a page once it was written, as before.

#### Connection information

- **FR-005**: The app MUST offer one shared info button with a popover wherever it shows another device it is connected
  to over iroh: next to the progress of linking on both devices, in the list of own devices, in the file manager's
  places that are another device or a contact, and for extension channels between vaults. The info MUST name one of:
  no connection (yet); direct on the local network; direct across the internet; through a relay, with the relay's
  host name; and, when several connections to the same device are open, one line per connection with its purpose.
  Every iroh connection the app opens or accepts MUST be covered; a new kind of connection must not need its own
  path reading.
- **FR-006**: The information MUST follow the connection while it is open, so a move from relay to direct shows
  without reopening it.
- **FR-007**: The information MUST show no key material and no numeric address. A private-network path is
  shown as the local network.
- **FR-008**: The same wording and the same states MUST appear in every place, and the
  texts MUST exist in German and English. The user-facing name is HaexVault, and the text says "iroh-Relay" or
  "Nostr-Relay", never a bare "Relay".
- **FR-009**: When the path stays a relay although both devices are on one local network, the reason as far as it is
  known (no local address offered, local discovery off, a firewall, the local network permission, FR-023) MUST be
  written to the diagnostic log. Counts and class names only: never an address (spec 098).

#### Local network permission (Android)

- **FR-020**: The Android app MUST declare `android.permission.ACCESS_LOCAL_NETWORK` in its manifest. Without it
  Android 17 (API 37), for an app that targets API 37, drops the app's traffic to and from devices on the local
  network. Everything that reaches another device there is affected: the link, the synchronization of own devices,
  file access to another device or a contact, and extension channels (the covered set of FR-005).
- **FR-021**: The app MUST ask the person for the permission before the first use of the local network, in its own
  words first (what it is for: finding and reaching the person's other devices on the same network; that everything
  still works without it, only slower, through an iroh-Relay) and then through the system dialog. It asks when the
  person starts a link (both devices) and when the synchronization of own devices starts, while the permission is
  neither granted nor refused for good. The system is asked every time; no flag of the app stands in for the answer,
  because the person can change it in the system settings at any moment.

  > _Amended by [spec 127](../127-first-start-onboarding/spec.md) (FR-012), effective with its permission module: the
  > app asks by itself only while the permission was never answered, so not again after a first refusal. The permission
  > can then be allowed from the connection info or spec 127's permissions page._

- **FR-022**: Without the permission nothing stops: link, synchronization, file access and extension channels run
  through the iroh-Relay. The connection info (FR-005) says that the local network is blocked because HaexVault is
  not allowed to use it, and offers to open the app's page of the system settings. This is a standing state, shown
  inline, not a toast (FR-018).
- **FR-023**: The state of the permission MUST be part of the relay reason line of the diagnostic log (FR-009) as one
  word: granted, denied, or not required (a platform or an Android version without it).
- **FR-024**: Where the platform has no such permission nothing is asked, shown or logged beyond FR-023's "not
  required". The check is made at the moment of asking, from the system, not from a version table in the app.

#### Pause and continue

- **FR-010**: When the connection of a link ends before the transfer is complete, the new device MUST keep what it
  has stored, MUST show the transfer as paused with its progress, and MUST NOT delete the vault. Only the person
  (cancel), a failure that cannot be continued (FR-013), or the end of the retention time (FR-014) removes it.
- **FR-011**: A paused transfer MUST continue by itself when the app is in the foreground, the main device is
  reachable and the retention time has not run out. It MUST continue without a new code, authenticated by the
  session secret of the first exchange, and MUST be sent only what the new device does not have yet.
- **FR-012**: A transfer that was paused and continued MUST end in the same state as one without a break: the same
  vault content, the same list, content keys and vault identity, and the link recorded the same way on both
  devices. A page received twice MUST NOT be applied twice.
- **FR-013**: A transfer that cannot continue (the retention time ran out, the other device no longer knows the
  link or was removed from the vault, the proof does not match, the protocol or schema versions differ, storage is
  full) MUST end with a clear message as a toast, and MUST offer to discard the partly filled vault and start with a new
  code. It MUST NOT continue on a wrong basis.
- **FR-014**: The main device MUST keep a link whose connection ended mid-transfer for a fixed retention time
  (default 24 hours, see Assumptions) so that the new device can continue; after it, the main device forgets the
  link and the new device is told so when it returns. The paused state MUST be shown on the main device as well, with
  the new device's name, and be cancellable there.
- **FR-015**: A paused transfer MUST survive the app being closed and opened again, on both devices, within the
  retention time. This includes an app that is ended during the
  transfer without a break being noticed first (the system closes it, the person swipes it away): from the host's
  plan on, the new device's vault is kept and offered for continuing.
- **FR-016**: On an Android version that allows it, the app MAY keep the transfer running while the screen is off
  with a foreground service that the person can see (a notification). This is an addition on top of FR-010 to
  FR-015, which MUST work without it, because iOS and other platforms have no such service.
- **FR-017**: The behavior MUST be the same on every platform the app runs on (Linux, Windows, macOS, Android, and
  iOS when it is built); a platform that cannot continue in the background MUST rely on pause and continue.
  The retention time counts from the start of the transfer, not from the break.

#### Feedback

- **FR-018**: Errors of this feature MUST show as toasts, never as inline lines. A paused transfer is a standing
  state, not a message, and MAY be shown inline with the way to continue or cancel. No success line is shown
  inside a component after continuing or finishing; the changed state is the confirmation.

### Key Entities

- **Transfer progress**: how many bytes of how many the snapshot of a link has gone over, on one side; the
  existing "done of total" in the size the pages are filled by. Nothing new is stored for it.
- **Connection path**: what the transfer is using right now: none yet, local network, internet, or a relay with a
  host name; changes while the transfer runs; never stored.
- **Paused link**: a link whose connection ended before the last page. On the new device it is the partly filled
  vault together with what is needed to prove itself to the main device again; on the main device it is the open
  link record with the new device's name. It ends by completion, cancel, failure (FR-013) or retention time (FR-014).
- **Local network permission**: the system's answer, per device, to whether HaexVault may use the local network:
  granted, denied, or not required. Never stored by the app (FR-021); read from the system when it matters.
- **Resume proof**: the proof, derived from the session secret of the first exchange, that the returning new
  device is the one the main device linked with. It carries no key material in clear and cannot be replayed.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: In a transfer longer than 5 seconds, both devices show a speed within 20 % of the real average within
  10 seconds of the start, and show none when the transfer has stood still for 5 seconds.
- **SC-002**: With the info open, a person can tell within 5 seconds whether the two devices are connected directly
  or through a relay, and the answer is right in every case of the two-device tests (direct local, relay-only).
- **SC-003**: A transfer broken at any point (before the first page, between pages, after the last page but before
  the end) and continued ends in the complete vault in every case of the two-device tests; the data sent in total is
  at most 10 % more than the vault's size plus one page.
- **SC-004**: Two devices on one local network link a vault of known size at no less than half the speed the file
  sync reaches between the same devices; the plan fixes the target in MB/s after its first measurement (2026-12-25:
  41.6 MB at 3.4 to 3.6 MB/s on a direct path, debug builds; the file sync is still to be measured).
- **SC-005**: On a phone, a standby of 10 minutes in the middle of a transfer does not lose the transfer: after the
  app returns to the foreground the transfer continues without a new code, on Android, and on iOS once it is built.
- **SC-006**: No test run leaves a partly filled vault behind after cancel, failure that cannot continue, or the end
  of the retention time.
- **SC-008**: On an Android 17 phone with the permission granted, a link, and the synchronization, with a device on the
  same Wi-Fi is on a local path within 5 seconds of the connection (measured once on 2026-12-15, with the permission
  granted by hand: 0.1 s). With the permission refused the link completes through the relay and the info says why.
- **SC-007**: In every two-device test of a transfer, at any sampled moment the percentages of the two devices differ by
  at most one percent or one page, and the main device's value is never above the new device's.

## Assumptions

- The retention time of a paused link is 24 hours by default. It is long enough for "put the phone away, come back
  later" and short enough that an abandoned link does not stay on the main device for good. The plan may adjust it
  with a reason.
- The main device, not the new device, keeps the authority to end a link (FR-014), because the new device's vault is
  not part of the account until the link completes (spec 024 FR-025).
- The size shown is the size the pages are filled by (the `Change::wire_size` count both sides already use), in
  decimal MB. It is the amount to transfer, not the size of the vault on disk; the difference is noted in the
  info text only if the plan finds it large.
- The squirrel is the existing loader sprite of the file lists; no new artwork is made.
- A foreground service on Android (FR-016) is out of the required scope of the first stage; the plan decides whether
  it is built with this spec or as a follow-up. FR-010 to FR-015 do not depend on it.
- iOS stays on the roadmap but has no build in CI yet (operator decision, 2026-11-23); this spec makes the
  behavior iOS needs, and iOS-specific checks are deferred until an Apple licence exists, never blocking.
- The path information relies on what iroh reports about the selected path of a connection; if iroh offers no
  reading of it on some platform, the info says "unknown" rather than guessing, and that gap is recorded as a bug.
- The first plan step for Story 4 was a measurement with the information of Stories 1 and 2. It found the cause on
  Android 17 (research R2a): the missing local network permission. Whether a second cause exists, for example in how
  pages are applied, is only known after the fix, from the speed measured on a direct path (T099).
- Chat with contacts uses Nostr and Blossom, not iroh, so it has no connection path to show and is out of scope
  (spec 072). Contacts' file access and extension channels do use iroh and are covered by FR-005.
- The path of every iroh connection is read and shown by one shared piece of code (one registry, one component), not
  once per feature. The two single-purpose readings that exist today (a log line of the sync node and the route of a
  file-access connection) are replaced by it.
- A continued transfer needs no second confirmation on the main device: the person already accepted this device, and
  the continuing device proves it is the same one (the session secret of the first exchange). To continue after the
  app was closed on the new device, the person enters the new vault's passphrase again, because the partly filled
  vault is encrypted with it.
