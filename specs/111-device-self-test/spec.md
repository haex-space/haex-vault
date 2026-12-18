# Feature Specification: Device self-test

**Feature Branch**: `docs/111-device-selftest`

**Created**: 2026-12-05

**Status**: Draft

**Input**: User description (operator, 2026-12-05): a test suite that the maintainers, and users who want to help, run on
real devices (Linux, macOS, Windows, Android) without doing anything by hand. It logs everything and says exactly which
check failed and why, so a failure can be followed up. Decisions of the operator: it uses the app's existing diagnostic
log (spec 098); dangerous or far-reaching actions are hidden behind the existing developer mode (spec 017 US12) and a
developer page, as Android has developer options; the suite runs only in a test vault: a published one (a vault file with known entries and
a passphrase generated for that build, delivered with the artifact) or a vault the person declares a test vault on the developer page (also one that syncs), to test their own
configuration and data state; the suite writes nothing that syncs, so nothing reaches another device; a test extension, installed like any extension, runs checks from inside a real extension frame. Out of
scope: running in a vault that is not a test vault, and replacing the CI end-to-end harness.

## Clarifications

### Session 2026-12-05 (operator)

- The diagnostic log of spec 098 is the log of the self-test; there is no log of its own.
- Developer mode stays the gate for what is dangerous or far-reaching, and the self-test gets a developer page, as Android
  has developer options.
- The self-test runs in a test vault only: the published one (known entries, a build-generated passphrase delivered with its artifact, never personal data) or one the person declared.
- A test extension, installed like any extension, runs the checks that need a real extension frame.
- The platform probe (spec 044, spec 109) is the seed: its steps move into the suite.
- Q: How is a test vault recognised? → A: First answer (same day): only the vault the project publishes, by its identity
  and content fingerprint. Changed by the operator the same day, see the next session.

### Session 2026-12-05 (operator, changed)

- On the developer page a person can declare any vault a test vault, so that their own configurations and data states
  can be tested: problems come from particular constellations, and a fixed test vault cannot reproduce them.
- The published test vault stays, as the common reference.
- Third change (operator, same day): a vault that syncs MUST be declarable, because a problem often shows in exactly that
  constellation, the sync itself included. The first proposed safeguard (refuse a vault that is linked to other
  devices) is withdrawn. Instead, a run writes its results and state only to storage that does not sync (tables whose name
  ends in `_no_sync`, and files of the device), so nothing it produces reaches another device or a server. The declared
  vault keeps syncing as before.

### Session 2026-12-05 (operator, runs and the test extension)

- A run starts only from inside the running vault, on the developer page: the person starts it there. Nothing outside
  the app (no command line, no debugging bridge) starts a run, so no passphrase is ever passed from outside and no consent
  logic is needed. Several devices mean one tap per device; the CI harness keeps the automated runs. A start from outside
  may be a later spec if the taps prove too slow.
- The suites that ship with the app (platform, files at the operating system's own file calls, the media server, the
  encryption test vectors, memory) run on the developer page. Everything that needs a real extension frame comes from a
  test extension that the person installs like any extension.
- The test extension keeps its results in its own tables that do not sync (extensions may own `_no_sync` tables), so
  nothing it produces leaves the device.
- Any extension may deliver suites, not only an official one: reports are claims that anyone can forge or change
  afterwards, so a fixed identity would protect nothing and only look like protection. Results are labelled with the
  extension that delivered them, and that is information, not trust.
- Two ways to submit a report: (1) an ordinary report without a security aspect and without personal data opens a public
  ticket in the project's GitHub repository with the logs attached; (2) a security finding, or a report that has to be
  handled in confidence, goes over a non-public channel to a mailbox on the project's server at haex.space.
- Results stay on the device until the person deletes them: no automatic expiry. The page shows the space they take
  and deletes one run or all of them, after a confirmation, permanently.
- A way to delete data from tables that do not sync, in the whole app and not only here, is wanted. It is a separate
  feature, not this spec: not every such table may be cleared (device keys, the journals of migrations and the ratchet
  state of the chat must stay), so it needs a list of what the person may clear. Here only the self-test's own results
  can be deleted.
- The developer page is a new settings category, "Entwickler", that appears only while developer mode is on, as the
  developer options appear on Android. The developer-mode switch stays where it is, in the settings of the extensions
  (spec 017 US12); only the self-test and its reports are on the new page, and the project-folder tools of the extensions
  stay where they are.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A person runs the self-test and gets a report (Priority: P1)

A maintainer, or a user who wants to help, has the test vault open on their device and developer mode on. They open the
developer page, start the self-test and wait. The suite runs on its own, check after check, and ends with a report: for
each check passed, failed, skipped (with the reason) or a measurement, plus what the device is (system, web view, app
version, model). They can read the report on the page and save it as a file to send to the maintainers.

**Why this priority**: Without a run and a report there is nothing to follow up. It is the whole point, and it is useful
on its own for the people who test on their own device.

**Independent Test**: On a device with the test vault open and developer mode on, start a run from the developer page
with the first suite and check that every check ends in one of the four outcomes, that the report names the device, and
that the saved file holds the same results as the page.

**Acceptance Scenarios**:

1. **Given** the test vault is open and developer mode is on, **When** the person starts the self-test, **Then** every
   check of the suite runs without further input and the person sees the results as they arrive.
2. **Given** one check fails, **When** the run goes on, **Then** the checks that do not depend on it still run, and the
   checks that do are reported as skipped with the failed check as the reason.
3. **Given** a finished run, **When** the person saves the report, **Then** the file holds every result, the environment
   and the log lines of the run, and no content of the vault.
4. **Given** a check does not apply on this system (a function the system does not offer), **When** it would run,
   **Then** it is reported as not applicable with the reason, not as failed.

5. **Given** saved results of earlier runs, **When** the person deletes one run or all of them and confirms, **Then** they
   are gone from the page and from the vault file, and the diagnostic log is not touched (it has its own rules, spec 098).

---

### User Story 2 - The self-test runs only in a test vault (Priority: P1)

A person who opens an ordinary vault, with developer mode on, cannot start the self-test there: the start is refused with
a message that says why, and nothing is read, written or run. Two kinds of vault are test vaults. The **published** one is
a vault file built for tests, with known entries and a passphrase generated for that build and delivered with its artifact; anyone can open it on their own device. A
**declared** one is a vault the person declared a test vault themselves (story 6). Both show on
screen that they are test vaults. The published one never syncs, links, shares or chats; a declared one keeps whatever sync it
had.

**Why this priority**: This is the guarantee that the self-test does not run where nobody agreed to it. Without it the
suite is unsafe to run on a device people use.

**Independent Test**: Open an ordinary vault with developer mode on and try to start the self-test: it is refused and the
vault is byte for byte unchanged. Open the published test vault and check that its entries are the known ones, that sync,
linking and sharing are refused, and that a banner names it a test vault.

**Acceptance Scenarios**:

1. **Given** an ordinary vault is open and developer mode is on, **When** the person tries to start the self-test,
   **Then** it is refused with a reason and no check runs.
2. **Given** the published test vault is open, **When** the person looks for sync, linking, sharing or the chat with contacts, **Then** each is
   refused or absent, and the vault never opens a connection for them.
3. **Given** the published test vault artifact and its paired passphrase, **When** anyone opens it on any supported system,
   **Then** it opens and holds exactly the documented entries.
4. **Given** a run changed a test vault, **When** the next run starts, **Then** it starts from the known state again (for
   the published one); a declared vault is not reset, because the run changed none of its entries.

---

### User Story 3 - Checks run inside a real extension frame (Priority: P2)

The person has the test extension installed (the published test vault ships with it). The self-test opens it, and it runs
the checks that only make sense from inside a real extension frame (the bridge, the frame's policy, the file streams of
spec 109), keeps each result in its own tables that do not sync, and the app puts them in the report next to the checks it
runs itself. Without the extension the page says so and offers to install it, and the checks built into the app still run.

**Why this priority**: The riskiest behavior of the extension host sits in the web view, differs per system, and cannot
be reached from outside the frame. The first suite for it is the file streams of spec 109, which today are checked in a
real frame on Linux only.

**Independent Test**: On Windows or macOS, run the suite with the test extension and check that the stream checks of
spec 109 (open, read ranges, play and seek a video, refused addresses, close) appear in the report with outcomes from the
real frame.

**Acceptance Scenarios**:

1. **Given** a test vault with the test extension installed, **When** the suite runs, **Then** the extension's checks run in its
   frame and each result reaches the report with its outcome and detail.
2. **Given** the frame cannot start (a policy blocks it, the web view refuses), **When** the suite runs, **Then** the
   report says the frame did not start and why, and the checks of the app itself still run.
3. **Given** a check inside the frame stalls, **When** its time is up, **Then** it is reported as failed with where it
   stalled, and the next check runs.

---

### User Story 4 - The reports of several devices are read side by side (Priority: P3)

A maintainer who has run the suite on several devices (a phone, a Windows and a macOS machine, a Linux machine) saves each
report as a file and merges them with a script into one table that lists each check per device, so a difference between
systems stands out.

**Why this priority**: The runs themselves are one tap per device, and reading five reports one by one hides the
differences between systems, which are what the suite is for. It comes after the run itself.

**Independent Test**: Save the reports of two devices of different systems and merge them: one table lists every check in
a row and each device in a column with its outcome and detail, and a check that only one device ran shows as absent for
the other.

**Acceptance Scenarios**:

1. **Given** the report files of several devices, **When** the maintainer merges them, **Then** one table lists each check
   per device with its outcome, and marks where a device has no result for a check.
2. **Given** reports from a published and from a custom test vault, **When** they are merged, **Then** the table keeps them
   apart (they are not compared as equals).
3. **Given** a file that is not a report or is damaged, **When** it is merged, **Then** it is named and left out, and the
   others are merged.

---

### User Story 5 - Measurements are reported, and judged only on reference devices (Priority: P3)

Some results are numbers, not passed or failed: the memory a big read costs, how long a video takes to start, how long a
jump takes. The report states them with the target of the specification beside them. They count as passed or failed only
on a device the maintainers mark as a reference device; on every other device they are information.

**Why this priority**: Real devices differ a lot in speed. A user's slow phone must not look like a defect, while a
reference device must show a regression.

**Independent Test**: Run the suite on a device that is not a reference device and on one that is, with the same slow
result forced; the first reports the number as information, the second fails the check.

**Acceptance Scenarios**:

1. **Given** a measurement over its target, **When** the device is not a reference device, **Then** the report shows the
   value and the target and the run is not failed because of it.
2. **Given** the same measurement, **When** the device is a reference device, **Then** the check fails with the value and
   the target.

---

### User Story 6 - A person tests their own vault configuration (Priority: P2)

A person has a problem that shows only with their configuration or data state, a vault that syncs with other devices
among them. On the developer page they declare that vault a test vault and run the self-test in it. The vault keeps
syncing as before; the run writes its results and state only to storage that does not sync, so nothing it produces reaches
another device or a server. The report says it ran in a custom test vault, and the person sends it to the maintainers,
who see checks, environment and log lines but no entries of the vault.

**Why this priority**: Problems come from particular constellations, and the person's own vault is the one that has the
problem. A fixed test vault cannot show it.

**Independent Test**: Declare a vault that is linked to a second device, run the self-test and check that the vault still
syncs, that the second device receives nothing the run produced, that the changes waiting to be sent are the same before
and after, and that the report is labelled custom and holds no entries.

**Acceptance Scenarios**:

1. **Given** any vault, a syncing one included, **When** the person declares it a test vault and confirms, **Then** it
   shows the banner and the self-test can run, and its sync is as it was.
2. **Given** a declared vault that syncs, **When** a run ends, **Then** nothing the run produced (results, state, log
   level, declaration) is in what the sync sends, and no other device of the group holds any of it.
3. **Given** a declared vault, **When** the person ends the declaration, **Then** it is an ordinary vault again and the
   results stay on the device only.
4. **Given** a run in a declared vault, **When** the report is saved, **Then** it is labelled custom and holds no entry,
   password, key or other content of the vault.

---

### User Story 7 - A person sends a report (Priority: P2)

After a run, the person chooses how to send the report. An ordinary report, without a security aspect and without
personal data, opens a public ticket in the project's repository, with a summary prefilled and the report to attach. A
security finding, or a report that must stay confidential, is sent over a non-public channel to a mailbox on the
project's server. In both cases the person sees what leaves the device before it does, and nothing is sent unless they
choose it.

**Why this priority**: A report that stays on the device helps nobody. The two ways fit the two kinds of report: the
public ticket is the quickest for most problems, and a security finding must never be public.

**Independent Test**: Run the suite with a failed check, choose the public ticket and check that the prefilled summary
holds the environment and the failed checks and none of a set of personal strings seeded on the device; choose the
private channel and check that what reaches the mailbox cannot be read without the project's key.

**Acceptance Scenarios**:

1. **Given** a finished run, **When** the person chooses the public ticket, **Then** the page shows what will be shared
   (summary and file), with personal details removed, and opens the ticket form of the project's repository with the
   summary prefilled; the person attaches the saved file and submits it themselves.
2. **Given** a finished run, **When** the person chooses the private channel, **Then** the page shows what will be sent
   and asks for confirmation; after it, the report is encrypted on the device before it leaves, sent to the mailbox, and
   the person gets a receipt they can quote.
3. **Given** the device is offline or the mailbox refuses the report, **When** the person sends it, **Then** the page says
   so, the report stays saved on the device, and nothing was sent.
4. **Given** the person has edited the report file, **When** they send it, **Then** it is sent as it is: the report is a
   claim of the sender and the maintainers treat it as one.

---

### Edge Cases

- The run is interrupted (the app closes, the vault locks and ends the process): the next start cleans up what the run
  left (files made for the checks) and the published test vault is brought back to its known state.
- The device has too little free space for the checks with big files: they are skipped with the reason and the free
  space, and the others run.
- Developer mode is switched off during a run: the run stops at the next check and the report says so.
- The published test vault was changed by hand: it no longer is the published one (its fingerprint differs), so the
  self-test refuses as in any vault, unless the person declares it a test vault of their own.
- A declared vault syncs while a run is going: what the run writes does not sync, and changes made by the person or by
  other devices meanwhile sync as usual.
- A declared vault is copied to another device as a file: the copy keeps the declaration and the results, which are stored
  in the vault file but never synced (ADR 0001: tables that do not sync still travel with the file), so it is a test
  vault there too.
- The test vault has the wrong passphrase or is damaged: the app says so as for any vault; nothing special runs.
- A system lacks a function (Android has no free paths): the checks that need it are not applicable with the reason, and
  the checks that test the refusal still run.
- A report is shared: it holds what the checks measured about the app and the device and the lines of the diagnostic
  log, never an entry or other content of the vault (spec 098 FR-009).
- A report holds a home folder, a user name, a host name or a network address of the device: the public summary and file
  have them removed or replaced; the private report may keep the detail the maintainers need, never a vault entry.
- The private report is larger than the mailbox accepts: the page says so and offers to send it without the log lines or to
  save it.
- The ticket form of the public repository cannot take a file from a link: the person attaches the saved file themselves,
  and the page says where it is.
- The results take a lot of space (nothing expires): the page shows how much, and deleting is one action.
- A stall in the web view: a check that gets no answer within its time fails with where it stopped.
- Two runs start at once: the second is refused while the first runs.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: Once started, the self-test MUST run all its checks without further input. Each check ends as passed,
  failed, skipped (with the reason) or not applicable (with the reason), or is a measurement. A failed check MUST NOT stop
  checks that do not depend on it.
- **FR-002**: The self-test MUST run only in a test vault: the published one, or one the person declared. In any other
  vault the start MUST be refused with a reason, and nothing MUST be read from it, written to it or run.
- **FR-003**: The published test vault MUST be a vault file built for tests only: its entries and settings are known and
  documented, it holds no personal data, and it has a build-generated passphrase delivered with its artifact. It MUST be possible to
  rebuild it from the project and to verify a copy against a published fingerprint. It MUST open on every supported
  system.
- **FR-004**: The published test vault MUST never sync, link to another device, share or exchange chat and contact
  messages (its per-build device keys are public, so a connection made with them would be open to impersonation), and the
  actions for these MUST be refused or absent in it. Every test vault MUST show on screen that it is a test vault.
- **FR-005**: The published test vault MUST be recognised by its fixed identity and the fingerprint of its content, never
  by a stored setting; a copy that differs from it is not the published test vault.
- **FR-006**: Developer mode (spec 017 US12) MUST be on for the self-test and its developer page to be available, and
  the actions that are dangerous or far-reaching MUST be available only behind it. Developer mode stays a setting of the
  device.
- **FR-007**: On the developer page a person MUST be able to declare any vault a test vault, one that syncs included,
  after a confirmation that says what the self-test does: it reads the configuration and state of the app and the device,
  and writes only its own results to storage that does not sync. The declaration MUST be stored in the vault file in
  storage that does not sync, so a file copy keeps it and a sync never carries it to another device.
- **FR-008**: A run MUST write nothing that syncs and MUST NOT cause anything to be sent to other devices or servers by
  itself: its results, state, log level and declaration go to tables that do not sync and to files of the device. This
  MUST hold in every vault and MUST be checked by comparing what the sync would send before and after a run.
- **FR-009**: A person MUST be able to end the declaration of a vault they declared, after a confirmation. The published
  test vault cannot be undeclared.
- **FR-010**: A developer page MUST list the suites and their checks, start a run (the only way a run starts: nothing outside the app starts one), as a settings category that appears only while developer mode is on, show the results as they arrive, show
  the environment, and save the report as a file.
- **FR-011**: The checks that need a real extension frame MUST come from test extensions that the person installs like any
  extension; any extension that follows the published contract for delivering results MAY deliver suites (the published
  test vault ships with the project's own installed). A test extension keeps its results in its own tables that do not
  sync, and the app reads them by that contract. The report MUST label each result with the extension that delivered it;
  that is information and not a claim of trust, and the results of an extension are untrusted data (limited in size, text
  never shown as markup). If no test extension is installed, the page MUST say so and offer to install the project's, and
  the suites built into the app MUST still run. If a frame does not start, the report MUST say so and why.
- **FR-012**: The app's own checks MUST cover what the extension cannot reach: the platform's capabilities, files at the
  operating system's own file calls, the media server, the encryption test vectors and the memory of the app. The steps of
  the platform probe MUST move into the suite.
- **FR-013**: A report MUST hold, per check, its name, suite, outcome, duration and detail, and for a failure what was
  tried and what was seen. Per run it MUST hold the start and end, a summary, whether the run was in the published or in a
  custom (declared) test vault, and the environment: operating system and version, web view and version, app version,
  device model, memory and free space. It MUST NOT hold an entry, password, key or other content of the vault. It MUST
  exist as a file for programs and as text for people.
- **FR-014**: The self-test MUST write its steps to the existing diagnostic log (spec 098) and MUST NOT keep a log of its
  own. The report MUST carry the lines of that log from the run. A run MAY raise the log level for its duration and MUST
  restore it afterwards.
- **FR-015**: A failed check MUST record what helps to follow it up without running it again: for a refused request the
  status and the policy violation seen, for a file the operation and the system's error, for a stalled step where it
  stopped.
- **FR-016**: A measurement MUST be reported as a value with the target of its specification beside it. It MUST count as
  passed or failed only on a device marked as a reference device; otherwise it is information.
- **FR-017**: A script MUST merge the saved reports of several devices into one table (each check in a row, each device in
  a column), keep published and custom runs apart, name a file it cannot read and still merge the rest.
- **FR-018**: A run MUST leave no files of its own behind (files made for the checks are removed, also after an
  interruption at the next start) and MUST restore the published test vault to its known state; it changes no entry of any other vault.
- **FR-019**: Only one run MUST run at a time: a second start while one runs is refused with the reason.
- **FR-020**: The self-test MUST NOT send a report or anything else off the device by itself. A report leaves the device
  only by the person's choice of one of the two ways of FR-021 and FR-022, after they have seen what leaves, or when they
  save and send it themselves.
- **FR-021**: The page MUST offer to share an ordinary report as a public ticket in the project's repository: it opens the
  ticket form with a summary prefilled (environment and failed checks) and tells the person where the saved report file is
  to attach it. What is shared MUST have the personal details of the device removed (home folder and user name in paths,
  host name, network addresses) and MUST be shown to the person first: the summary exactly as the link carries it and the
  file to attach in full, so the person can check that nothing personal is left that the removal did not find. The app
  does not submit the ticket.
- **FR-022**: The page MUST offer to send a report over a non-public channel to a mailbox on the project's server, for
  security findings and for reports that must stay confidential. The report MUST be encrypted on the device to the
  project's published public key before it leaves, the page MUST show the whole report as it will be sent before the
  person confirms, and the page MUST show a receipt.
  If the device is offline or the mailbox refuses the report, nothing is sent, the report stays saved, and the page says so.
- **FR-023**: The page MUST say which way fits which report (a security finding is never to be put in a public ticket), and
  MUST NOT use the private channel for anything but the person's report.

- **FR-024**: Results and saved reports MUST stay on the device until the person deletes them. The page MUST show the space
  they take and MUST delete one run or all of them after a confirmation. Deleting MUST remove them from the vault file,
  not only hide them. Deleting results MUST NOT touch the diagnostic log, which has its own rules (spec 098).

### Key Entities

- **Test vault**: A vault the self-test may run in. Either the **published** one (a vault file built for tests: known
  entries and settings, a build-generated passphrase delivered with the artifact and a fingerprint, the test extension installed, never synced, linked or
  shared) or a **declared** one (any vault a person declared a test vault, one that syncs included).
- **Declaration**: The mark that a vault is a test vault, stored in the vault file in storage that does not sync.
- **Suite**: A named group of checks (for example the platform checks, the file streams) that can be run alone.
- **Check**: One thing the self-test verifies; ends passed, failed, skipped or not applicable, or is a measurement.
- **Measurement**: A check whose result is a value; judged against a target only on a reference device.
- **Reference device**: A device the maintainers mark as the yardstick for measurements.
- **Test extension**: An extension, installed like any other, that follows the published contract for delivering results: it runs the checks needing a real extension frame and keeps its results in its own tables that do not sync. The project's own is signed and ships in the published test vault.
- **Submission**: The person's sending of a report, either as a public ticket or over the non-public channel to the
  project's mailbox.
- **Run and report**: One execution of the suites, and its structured result with the environment and the log lines.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: On a device with the test vault open and developer mode on, a person starts a full run and has a complete
  report on the page and as a file without touching the device again, within 15 minutes on a reference device.
- **SC-002**: For each of a fixed list of faults introduced on purpose (a policy that blocks the frame, a file that cannot
  be opened, a stalled step), the report names the failing check and a cause that matches the fault; for all of them,
  without running the check again.
- **SC-003**: In a vault that is neither the published test vault nor declared, starting the self-test runs no check, and
  the vault file is byte for byte the same before and after the attempt.
- **SC-004**: The published test vault opens on Linux, macOS, Windows and Android with the passphrase paired with its artifact, holds
  exactly the documented entries, and opens no connection for sync, linking, sharing or the chat.
- **SC-005**: A maintainer merges the reports of at least four devices (one per system) with one command and gets one table
  with each check in a row and each device in a column.
- **SC-006**: A person who has not seen the project opens the test vault, switches on developer mode, runs the suite and
  saves the report within 10 minutes, following the steps the app shows.
- **SC-007**: Every report holds the environment fields of FR-013 and the log lines of the run, in every run.
- **SC-008**: The same slow measurement fails the check on a reference device and only informs on any other device.
- **SC-009**: In a declared vault that syncs, the changes waiting to be sent are the same before and after a run, and
  the vault syncs as before.
- **SC-010**: After a run in a declared vault of a group of two devices, the second device holds no result, log line or
  declaration of the run.
- **SC-011**: No report of a run in a declared vault holds any entry content of that vault, checked on a vault seeded with
  known secrets: none of them appears in the report or its log lines.
- **SC-012**: A report shared as a public ticket holds none of a set of personal strings seeded on the device (user name,
  home folder, host name, network address), checked on every system.
- **SC-013**: A report sent over the non-public channel cannot be read by anyone without the project's private key,
  including whoever runs the server; and a person who chose it sees a receipt, or a clear reason that nothing was sent.
- **SC-014**: After the person deletes all results, none of them can be read from the vault file or shown on the page, and
  the vault is otherwise unchanged.

## Assumptions

- The first suites are the checks of the platform probe and the file streams of spec 109; later specs add suites. This
  spec fixes the framework, the test vault, the test extension, the page and the merging of reports.
- The published test vault is imported or opened like any vault file; no new way to open a vault is needed. Its
  generated passphrase is distributed only with its artifact, not committed to git. A declared vault keeps its own passphrase.
- Developer mode stays a setting of the device (spec 017 US12); the test vault is an additional requirement and not a
  second developer switch.
- The test extension is signed and installed through the normal extension install, so the extension trust
  model does not change.
- Reports stay on the device until the person chooses to share them (FR-020). A report is not authenticated: anyone can
  write or change one, so the maintainers treat it as a claim; the private channel is for confidentiality, not for proof
  of origin.
- Deleting data from tables that do not sync in general is a separate feature and not part of this spec; here only the
  self-test's own results and saved reports can be deleted (FR-024).
- The public ticket needs no account of the project: the person uses their own GitHub account in the browser. A ticket form
  cannot take a file from a link, so the person attaches the saved file; the prefilled text stays short enough for a link.
- The mailbox on the project's server (haex.space) is a component of the server's repository that accepts encrypted
  reports, with a size limit and a rate limit, and stores only what it cannot read. It and the project's key pair are a
  dependency of FR-022 and are specified and built there; this spec fixes what the app sends and shows.
- The marking of a reference device is a choice of the maintainers on their devices, made on the developer page.
- The CI end-to-end harness (Linux and Android emulator) stays as it is; this suite adds real-hardware runs on systems the
  harness does not drive (Windows, macOS) and on physical phones.
- Only the published test vault is recognised by its identity and fingerprint (FR-005); a declared vault is recognised by
  its stored declaration. The declaration is the person's decision for their own vault, behind developer mode and a
  confirmation; the protection of other devices is that a run writes nothing that syncs (FR-008), not a refusal to declare.
- Results, state and the declaration live in tables whose name ends in `_no_sync` and in files of the device. That is a
  documented exception to ADR 0001 (persistent per-device rows are normally synced), as ADR 0026 is for the chat
  ratchet: the rows contain device details that must not reach other devices. ADR 0001 also notes that such rows travel
  with a copy of the vault file; the self-test accepts that.
- Suites that would write entries or settings of the vault itself (none yet) are not part of this spec; they would run
  only in the published test vault or a standalone copy, and a later spec would define them.
- A vault lock ends the process (ADR 0003), so a run in progress ends with it.
- Reports carry device details (system, model) on purpose. The diagnostic log holds no content of a vault (spec 098
  FR-009), so the log lines of a run are safe to share; the report adds none. The checks of the first suites read the
  device and the app and write temporary files outside the vault, so they need no vault writes beyond the results.
