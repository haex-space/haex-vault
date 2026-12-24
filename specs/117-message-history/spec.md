# Feature Specification: Message history

**Feature Branch**: `spec/116-message-history`

**Created**: 2026-12-08

**Status**: Done 2026-12-22 (built in PRs A–F and the polish; the manual quickstart M1–M9, T045, is the operator's)

**Input**: User description (operator, 2026-12-08): the person must be able to read again, later, every error message that
came up, for example in a toast. Toasts are short-lived and gone quickly. A person must be able to follow such a message
up later in peace and, where needed, open a bug ticket with it. In the same session: "we need this for everything", also
for logs that never showed up in a toast. The decisions of the same session are below.

## Background

Every success and every failure in haex-vault shows as a toast (constitution rule `haex-vault-ui-feedback`): a short
message in a corner that disappears after a few seconds. A person who looked away, who had several toasts at once, or who
wants to report a problem later has nothing left to read. The only lasting trace is the diagnostic log of spec 098. That
log is a file in the vault's folder. It holds what the backend and the interface wrote to their logs, but not what the
toasts said, and it can only be read by opening the folder or sharing the file.

This spec gives the person one page in the app where they can read, at their own pace, everything the app has told them
and everything it has logged: every toast, and every line of the diagnostic log, including those that never showed as a
toast. From any entry they can open a bug ticket the way spec 111 defines it.

## Decisions

Decided by the operator on 2026-12-08:

- **Every toast is kept**: errors, warnings, successes and information. The page filters them by kind.
- **Log lines that never were a toast are on the page too** ("we need this for everything"). The page shows the
  toasts, the lines of the diagnostic log (spec 098) and the log entries of the extensions (spec 017 US5) in one list,
  ordered by time. The log of the MCP agents is not on the page.
- **Kept in the vault, on this device only.** Nothing of the history syncs to other devices. It is bounded and the person
  can clear it.
- **Only a settings page.** There is no bell, counter or panel in the window manager.
- **Nothing before the unlock.** A toast shown before a vault is unlocked is not kept, in memory or anywhere, as spec 098
  FR-008 decided for the log.
- **Tickets as in spec 111** (FR-021 to FR-023): an ordinary problem opens a prefilled public ticket in the project's
  repository, with personal details removed and shown to the person first; a security finding, or anything that must stay
  confidential, goes over the non-public channel. The app never submits a ticket by itself.

Derived from these decisions and from spec 098 (to be confirmed in `/speckit-clarify`):

- **The diagnostic log stays as spec 098 defines it** and is not changed into something else. Its lines are read from it,
  not copied.
- **The toasts are kept inside the encrypted vault, not in the log file.** A toast's text can hold vault content (the name
  of an entry, a contact or a file, "„Bank" gelöscht"), and spec 098 FR-009 forbids vault content in the plain log file.
  So toasts live in a table of the vault that does not sync, and the page merges them with the log lines by time.

## Clarifications

### Session 2026-12-08

- Q: Are toasts shown before the unlock kept? → A: No. Nothing is kept before the unlock, in memory or anywhere, as
  spec 098 FR-008 decided for the log.
- Q: Which other device-local logs are on the page? → A: The logs of the extensions (spec 017 US5, today shown in each
  extension's settings) are on the page too, read where they are. The log of the MCP agents (spec 021) is a record of
  actions, not a history of messages, and stays with the agents.
- Q: How is "Verlauf leeren" done while spec 112's deletion is unbuilt? → A: Through spec 112's one deletion of device
  data (US2). This spec builds US1 to US4 first; US5 follows once spec 112 US2 is merged.
- Q: When does the confidential channel of spec 111 FR-022 come? → A: Later, built once together with spec 111. Until
  then the page offers the public ticket and the copy, and says that a security finding never goes into a public ticket
  but is copied and reported through the project's private security reporting.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - The person reads a toast they missed (Priority: P1)

A toast appeared while the person was looking elsewhere, or several toasts came at once and vanished before they could be
read. The person opens the settings, goes to "Meldungen" and finds the toast with its time, its kind and its full text.

**Why this priority**: It is the original problem. Without it, nothing the app says can be read a second time.

**Independent Test**: Cause three toasts in a row (a success, a warning, an error), wait until they have disappeared, open
"Meldungen" and check that all three are there, newest first, each with time, kind and text.

**Acceptance Scenarios**:

1. **Given** an unlocked vault, **When** any toast is shown (error, warning, success or information), **Then** the page
   "Meldungen" lists it with the time it was shown, its kind, its full text and, when an extension raised it, the
   extension's name.
2. **Given** the page is open, **When** a new toast is shown, **Then** it appears at the top of the list without a reload.
3. **Given** the app was closed and the vault unlocked again on the same device, **When** the person opens "Meldungen",
   **Then** the toasts of the earlier session are still listed.
4. **Given** a toast whose text was cut or wrapped in its corner, **When** the person opens its entry, **Then** the whole
   text can be read and copied.

---

### User Story 2 - The person sees what happened around a failure, including what never was a toast (Priority: P1)

A failure showed as one short sentence ("Die Datei ist beschädigt"). The person wants to know more. On "Meldungen" the
log lines of the diagnostic log appear in the same list as the toasts, so the lines the backend and the interface wrote
just before and after the toast stand right next to it. The person can also look at log lines on their own: a warning the
backend logged without showing anything is on the page too.

**Why this priority**: The operator asked for it explicitly. A toast alone rarely tells the cause; the lines around it do.

**Independent Test**: Make a known step fail that logs a cause and shows a short toast (a wrong file for the import). Open
"Meldungen" and check that the toast and the log line with the cause are both in the list, next to each other in time.
Then trigger a backend warning that shows no toast and check that it is listed as a log line.

**Acceptance Scenarios**:

1. **Given** the diagnostic log holds lines of the open vault, **When** the person opens "Meldungen", **Then** those lines
   are in the list together with the toasts, ordered by time, each line with its time, level and origin.
2. **Given** an entry of the list, **When** the person opens it, **Then** they can jump to the moment it happened and see
   the entries just before and after it, whatever their source.
3. **Given** "Protokoll" is at "Standard", **When** the person opens "Meldungen", **Then** the list shows the lines that
   level writes, and the page says that "Ausführlich" (spec 098) writes more lines and where to switch it.
4. **Given** the diagnostic log cannot be read (it is missing, damaged or not writable), **When** the person opens
   "Meldungen", **Then** the toasts are still listed and one error toast says the log lines cannot be shown.

---

### User Story 3 - The person filters and searches the list (Priority: P2)

The list grows quickly when successes and information are kept. The person narrows it to what they are looking for: only
errors, only toasts, only one origin, or a word they remember.

**Why this priority**: Every toast is kept by decision, so without filters the errors drown among the successes.

**Independent Test**: Fill the history with toasts of all four kinds and log lines of all levels, then check each filter
and the search alone and in combination.

**Acceptance Scenarios**:

1. **Given** the list, **When** the person chooses a kind (error, warning, success, information), **Then** only entries
   of that kind are shown; log lines count by their level (`ERROR` as error, `WARN` as warning, `INFO` and `DEBUG` as
   information).
2. **Given** the list, **When** the person chooses one or more sources (toasts, log lines, extension logs; none chosen
   means all), **Then** only entries of those sources are shown.
3. **Given** the list, **When** the person types a text, **Then** only entries whose text or origin contains it are
   shown, without regard to upper and lower case.
4. **Given** filters are set, **When** the person leaves the page and comes back in the same session, **Then** the
   filters are as they left them.
5. **Given** filters hide every entry, **When** the list is empty, **Then** the page says that no entry matches and
   offers to reset the filters.

---

### User Story 4 - The person opens a bug ticket from an entry (Priority: P2)

The person has found the entry that shows the problem and wants it fixed. From the entry they open a bug ticket. The app
prepares the ticket text from the entry and its neighbours, shows exactly what will be shared, and then hands it to the
way spec 111 defines: a public ticket in the project's repository, or the non-public channel for a security finding.

**Why this priority**: It closes the loop the operator named (opening bug tickets with it), but reading the history (US1,
US2) is useful without it.

**Independent Test**: Choose an error toast whose text holds a seeded personal string (user name in a path, host name),
open "Ticket öffnen", check that the preview holds the entry, the neighbouring lines, the app version and the operating
system, and none of the seeded personal strings; choose the public ticket and check that the ticket form opens prefilled.

**Acceptance Scenarios**:

1. **Given** an entry, **When** the person chooses "Ticket öffnen", **Then** the app shows a preview of what will be
   shared: the entry, the entries of a short time window around it, the app version, the build and the operating system,
   with the personal details of the device removed as spec 111 FR-021 defines. The preview holds every text that leaves,
   in full and as it leaves, and nothing leaves before the person chooses a way.
2. **Given** the preview, **When** the person chooses the public ticket, **Then** the project's ticket form opens in the
   browser with the summary prefilled, and the page says how to attach the full text if it is too long for the form.
3. **Given** the confidential channel of spec 111 FR-022 exists, **When** the person chooses it in the preview, **Then**
   the report goes over that channel; until it exists, the preview says to copy a security finding and report it through
   the project's private security reporting.
4. **Given** the preview, **When** the person reads it, **Then** the page says which way fits which problem, and that a
   security finding never belongs in a public ticket (spec 111 FR-023).
5. **Given** an entry, **When** the person chooses "Kopieren", **Then** the same text as the preview is copied, so it can
   be used anywhere.

---

### User Story 5 - The person clears the history (Priority: P3)

The person wants a clean start before reproducing a problem, or does not want old messages kept.

**Why this priority**: The history is bounded anyway; clearing by hand is a convenience and a privacy choice.

**Independent Test**: Fill the history, clear it, confirm, and check that the page lists no kept toast and no log line
from before the clearing, and still lists none after a restart; the entries of the extension logs stay, since they have
their own deletion (FR-009); new entries start from the clearing on.

**Acceptance Scenarios**:

1. **Given** the page, **When** the person chooses "Verlauf leeren" and confirms, **Then** every kept toast and every
   line of the vault's diagnostic log on this device is deleted, the entries of the extension logs stay, and new entries
   start from that moment.
2. **Given** the confirmation, **When** the person cancels, **Then** nothing is deleted.

### Edge Cases

- **Many toasts in a burst** (a loop that fails a hundred times): every toast is kept up to the bound, and the list stays
  responsive; repeated identical toasts within a short time may be shown as one entry with a count.
- **A toast that replaces another** (same id, e.g. a progress toast that ends in success or error): the history keeps the
  final state as one entry with the time it was first shown and the time it ended.
- **A toast before the vault is unlocked** (a wrong passphrase, a vault that does not open): it is not kept, in memory
  or anywhere else, as spec 098 FR-008 keeps nothing before the unlock.
- **A toast while the vault is being closed or locked**: kept if the vault was still open when it was shown, otherwise
  handled like a toast before the unlock.
- **Two windows or tabs of the same vault show the same toast** (constitution rule: a fixed id for one store error): the
  history keeps it once.
- **The log rotates or is cut** (spec 098 FR-011): its oldest lines leave the page with it; the page says how far back
  the log lines reach.
- **A very long toast text or stack**: kept in full up to the same limit spec 098 applies to a message, and marked when
  cut.
- **The vault's folder is copied to another device**: the log files go with the folder (spec 098 FR-017); the kept toasts
  go with the vault file but are only shown on the device that wrote them.
- **The language of the app changes**: a toast is kept with the text it was shown in.
- **A phone**: the page works on Android with the same features; the ticket form opens in the system browser.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: The settings MUST offer a page "Meldungen" in the general settings, next to "Protokoll" (spec 098), that is
  found through the settings search. The window manager MUST NOT get an icon, counter or panel for it.
- **FR-002**: Every toast shown while a vault is unlocked MUST be kept, also when the diagnostic log of that vault could
  not be attached, and a toast shown before the unlock MUST NOT be kept or buffered: errors, warnings, successes and information, including those shown for an extension (spec 017) and
  those shown when the system did not show a notification (spec 043 FR-023). A toast MUST be kept with the time it was
  shown, its kind, its title and description as shown, and its origin (the part of the app or the extension that raised
  it). The cause behind an error is in the log lines next to it (FR-004, FR-006).
- **FR-003**: Kept toasts MUST be stored inside the encrypted vault, in data that is not synced (`_no_sync`), so that no
  other device sees them and no toast text lies in a plain file.
- **FR-004**: The page MUST show the lines of the open vault's diagnostic log (spec 098) and the log entries the
  extensions wrote on this device (spec 017 US5) in the same list as the toasts, ordered by time, each with its time,
  level and origin (for an extension entry, the extension's name). The page MUST read these lines where they are kept and
  MUST NOT keep a second copy of them. The log of the MCP agents (spec 021) MUST NOT be on the page.
- **FR-005**: The list MUST show the newest entry first, MUST add new toasts and new log lines while the page is open,
  and MUST stay usable with the full bound of entries.
- **FR-006**: Opening an entry MUST show its full text (and stack, for a log line that has one), let the person copy it,
  and show the entries of every source within a short window before and after it.
- **FR-007**: The page MUST filter by kind (error, warning, success, information; a log line counts by its level), by
  source (toasts, log lines, extension logs; none chosen means all) and by a text, alone and together. Filters MUST stay set for the rest of the session.
- **FR-008**: The kept toasts MUST be bounded: a toast older than 30 days or beyond the newest 500 MUST be deleted. The
  log lines follow the bounds of spec 098 FR-011. The page MUST say how far back each source reaches.
- **FR-009**: The page MUST offer "Verlauf leeren", which after a confirmation deletes every kept toast and empties the
  vault's diagnostic log on this device, through the deletion of device data of spec 112 (one implementation). The
  extension logs keep their own deletion.
- **FR-010**: From any entry the person MUST be able to open a bug ticket. The app MUST first show what will be shared:
  the entry, the entries of the time window around it, the app version, the build and the operating system, with the
  personal details of the device removed as spec 111 FR-021 defines. The app MUST NOT submit a ticket by itself.
- **FR-010a**: The preview MUST show every text that leaves the device in full and exactly as it leaves: the ticket title,
  the body the link carries and, when the link is shortened, the full text that goes to the clipboard. Nothing is opened
  or sent before the person has seen it there and chosen a way, so they can check that nothing personal is left
  that the removal did not find.
- **FR-011**: The public ticket MUST be the one spec 111 FR-021 defines, and the removal of personal details MUST be the
  same single implementation for both specs, whichever spec is built first. The confidential channel of spec 111 FR-022
  MUST be offered on this page once it exists; it is built with spec 111, not here.
- **FR-012**: The page MUST say which way fits which problem, and that a security finding never belongs in a public
  ticket; until the confidential channel exists, it MUST say to copy such a finding and report it through the project's
  private security reporting.
- **FR-013**: The page and a ticket MUST NOT contain a password, key or passphrase. A toast text MUST be
  kept as shown; a ticket MUST NOT carry vault content unless the person sees it in the preview first.
- **FR-014**: A failure to keep a toast or to read the log MUST NOT stop the app or the toast itself. A failure to read
  the log MUST be shown as an error toast while the page is open, once when the log turns unreadable and not again with
  every refresh (a toast is itself kept and would trigger the next refresh), and the toasts MUST still be listed.
- **FR-015**: Kept toasts MUST be removed with their vault, and closing the vault MUST stop keeping toasts for it.
- **FR-016**: The page MUST work the same on every platform the app runs on (Linux, Windows, macOS, Android).

### Key Entities

- **Kept toast**: one toast shown in an unlocked vault: when it was shown (and ended, if it was replaced), its kind
  (error, warning, success, information), its title and description, its origin (app area or extension), and how often
  it repeated. Lives in the vault, not synced, bounded by age and count.
- **Log line**: a line of the vault's diagnostic log as spec 098 defines it (time, level, origin, text), or an entry an
  extension wrote to its log (time, level, extension, text). Read where it is kept, not stored again.
- **History entry**: what the page lists: either a kept toast or a log line, with one common time, kind and origin, so
  both can be ordered and filtered together.
- **Ticket draft**: the text prepared from an entry and its neighbours, plus environment, with personal details removed;
  shown to the person, then copied, opened as a public ticket or sent over the confidential channel (spec 111).

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: 100 % of the toasts shown while a vault is unlocked are found on "Meldungen" afterwards, in a test that
  shows at least one toast of each kind and one from an extension.
- **SC-002**: A person who missed a toast finds it on "Meldungen" in under 30 seconds, starting from an open vault.
- **SC-003**: For a failure that logs its cause and shows a short toast, the cause is visible next to the toast on the
  page, without opening any file.
- **SC-004**: The page opens and filters a full history (500 toasts plus the largest log of spec 098) in under one second
  on the slowest supported device.
- **SC-005**: A ticket preview holds none of a set of personal strings seeded on the device (user name, home folder in a
  path, host name, IP or MAC address), and the title and body the link carries are, character for character, texts the
  preview shows.
- **SC-006**: A person can go from an error entry to a prefilled public ticket form in at most three steps.
- **SC-007**: After "Verlauf leeren" and a restart, the page lists no kept toast and no diagnostic-log line from before
  the clearing; entries of the extension logs are still listed, as FR-009 keeps them.

## Assumptions

- Spec 098 is built and its log format (time, level, origin, text per line) is stable; this spec only reads it.
- Spec 111's ticket parts (FR-021 to FR-023) are not built yet. Whichever of the two specs is built first builds the shared
  removal of personal details and the public ticket form; the confidential channel comes with spec 111.
- Spec 112 US2 (deletion of device data) is built before US5 of this spec.
- The bound of 30 days and 500 kept toasts follows the option the operator chose on 2026-12-08 ("e.g. 30 days / 500
  entries") and may be tuned during planning.
- System notifications of the operating system (chat messages, extension notifications the system shows) are not toasts
  and are not kept; only what shows inside haex-vault's window as a toast is.
- The time window around an entry for its neighbours and for the ticket is a few seconds before and after; the exact
  width is a planning detail.
- The diagnostic log keeps its own rules (level, 24-hour end of "Ausführlich", no log before the unlock); this spec does
  not change them except that "Verlauf leeren" empties it.
