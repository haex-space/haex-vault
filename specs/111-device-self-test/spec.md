# Feature Specification: Device self-test

**Feature Branch**: `docs/111-device-selftest`

**Created**: 2026-12-05

**Status**: Draft

**Input**: User description (operator, 2026-12-05): a test suite that the maintainers, and users who want to help, run on
real devices (Linux, macOS, Windows, Android) without doing anything by hand. It logs everything and says exactly which
check failed and why, so a failure can be followed up. Decisions of the operator: it uses the app's existing diagnostic
log (spec 098); dangerous or far-reaching actions are hidden behind the existing developer mode (spec 017 US12) and a
developer page, as Android has developer options; a purpose-built test vault (a vault file with known entries and a
well-known passphrase, for tests only, opened by the maintainers and other users on their own devices) is the only place
the suite runs, so it can never touch personal data; a test extension in that vault runs checks from inside a real
extension frame. Out of scope: running against a personal vault, and replacing the CI end-to-end harness.

## Clarifications

### Session 2026-12-05 (operator)

- The diagnostic log of spec 098 is the log of the self-test; there is no log of its own.
- Developer mode stays the gate for what is dangerous or far-reaching, and the self-test gets a developer page, as Android
  has developer options.
- The self-test runs in a purpose-built test vault only: known entries, a well-known passphrase, never personal data.
- A test extension installed in the test vault runs the checks that need a real extension frame.
- The platform probe (spec 044, spec 109) is the seed: its steps move into the suite.
- Q: How is a test vault recognised? → A: By the fixed identity and content fingerprint of the vault the project
  publishes, so no stored switch of a personal vault can turn it into one (FR-005). A signed marker for test vaults of
  the maintainers' own making is possible later and is not part of this spec.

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
   and the log lines of the run, and nothing that is not in the test vault.
4. **Given** a check does not apply on this system (a function the system does not offer), **When** it would run,
   **Then** it is reported as not applicable with the reason, not as failed.

---

### User Story 2 - The self-test runs only in the test vault (Priority: P1)

A person who opens a personal vault, with developer mode on, cannot start the self-test there: the start is refused with
a message that says why, and nothing is read, written or run. The test vault is a vault file built for tests, with known
entries and a well-known passphrase; anyone can open it on their own device. It never syncs, links to another device or
shares, and it says on screen that it is a test vault.

**Why this priority**: This is the guarantee that testing can never touch personal data. Without it the suite is unsafe
for anyone to run on a device they use.

**Independent Test**: Open a personal vault with developer mode on and try to start the self-test: it is refused and the
vault is byte for byte unchanged. Open the test vault and check that its entries are the known ones, that sync, linking
and sharing are refused, and that a banner names it a test vault.

**Acceptance Scenarios**:

1. **Given** a personal vault is open and developer mode is on, **When** the person tries to start the self-test,
   **Then** it is refused with a reason and no check runs.
2. **Given** the test vault is open, **When** the person looks for sync, linking or sharing, **Then** each is refused or
   absent, and the test vault never opens a connection for them.
3. **Given** a published test vault and its published passphrase, **When** anyone opens it on any supported system,
   **Then** it opens and holds exactly the documented entries.
4. **Given** a run changed the test vault, **When** the next run starts, **Then** it starts from the known state again.

---

### User Story 3 - Checks run inside a real extension frame (Priority: P2)

The test vault has a test extension installed. The self-test opens it, and it runs the checks that only make sense from
inside a real extension frame (the bridge, the frame's policy, the file streams of spec 109) and reports each result to
the app, which puts them in the report next to the checks the app runs itself.

**Why this priority**: The riskiest behavior of the extension host sits in the web view, differs per system, and cannot
be reached from outside the frame. The first suite for it is the file streams of spec 109, which today are checked in a
real frame on Linux only.

**Independent Test**: On Windows or macOS, run the suite with the test extension and check that the stream checks of
spec 109 (open, read ranges, play and seek a video, refused addresses, close) appear in the report with outcomes from the
real frame.

**Acceptance Scenarios**:

1. **Given** the test vault with its test extension, **When** the suite runs, **Then** the extension's checks run in its
   frame and each result reaches the report with its outcome and detail.
2. **Given** the frame cannot start (a policy blocks it, the web view refuses), **When** the suite runs, **Then** the
   report says the frame did not start and why, and the checks of the app itself still run.
3. **Given** a check inside the frame stalls, **When** its time is up, **Then** it is reported as failed with where it
   stalled, and the next check runs.

---

### User Story 4 - A fleet of devices runs in a row (Priority: P2)

A maintainer with several devices on the desk (a phone over USB, a Windows and a macOS machine, a Linux machine) starts
the suite on each without touching the screen, from a command line or over a debugging bridge, and gets one table with the
outcome per device and check, and each device's full report.

**Why this priority**: Doing this by hand on real hardware is slow and error-prone, and does not scale. It is what the
product owner wants the suite for.

**Independent Test**: Start a run on a connected phone and on the desktop from one command; check that no step needs the
screen, that each device writes a report, that one table lists both devices, and that the exit status says whether every
check passed.

**Acceptance Scenarios**:

1. **Given** a device with the test vault and developer mode, **When** a run is started from the command line or the
   debugging bridge, **Then** it runs without the screen and ends with a report in a known place and a status.
2. **Given** a list of devices, **When** the maintainer runs them in a row, **Then** every device is run even if one
   fails or cannot be reached, and the table says which.
3. **Given** a device that is not in developer mode or has no test vault open, **When** a run is started from outside,
   **Then** it is refused with the same reason as on the page.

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

### Edge Cases

- The run is interrupted (the app closes, the vault locks and ends the process): the next start cleans up what the run
  left (files made for the checks) and the test vault is brought back to its known state.
- The device has too little free space for the checks with big files: they are skipped with the reason and the free
  space, and the others run.
- Developer mode is switched off during a run: the run stops at the next check and the report says so.
- The test vault was changed by hand: the next run says what differs from the known state and restores it, or refuses if
  it cannot.
- The test vault has the wrong passphrase or is damaged: the app says so as for any vault; nothing special runs.
- A system lacks a function (Android has no free paths): the checks that need it are not applicable with the reason, and
  the checks that test the refusal still run.
- A report is shared: it holds only what the test vault and the device report about themselves, never a personal entry.
- A stall in the web view: a check that gets no answer within its time fails with where it stopped.
- Two runs start at once: the second is refused while the first runs.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: Once started, the self-test MUST run all its checks without further input. Each check ends as passed,
  failed, skipped (with the reason) or not applicable (with the reason), or is a measurement. A failed check MUST NOT stop
  checks that do not depend on it.
- **FR-002**: The self-test MUST run only in a test vault. In any other vault the start MUST be refused with a reason, and
  nothing MUST be read from it, written to it or run.
- **FR-003**: A test vault MUST be a vault file built for tests only: its entries and settings are known and documented,
  it holds no personal data, and it has a well-known passphrase that is published. It MUST be possible to rebuild it from
  the project and to verify a copy against a published fingerprint. It MUST open on every supported system.
- **FR-004**: A test vault MUST never sync, link to another device or share, and the actions for these MUST be refused or
  absent in it. It MUST show on screen that it is a test vault.
- **FR-005**: A vault MUST count as a test vault only if it is the one the project publishes, recognised by that vault's
  fixed identity and the fingerprint of its content. No setting or marker stored in a vault MUST be able to turn it into a
  test vault. A copy that differs from the published one is not a test vault (it opens as any vault does).
- **FR-006**: Developer mode (spec 017 US12) MUST be on for the self-test and its developer page to be available, and
  the actions that are dangerous or far-reaching MUST be available only behind it. Developer mode stays a setting of the
  device.
- **FR-007**: A developer page MUST list the suites and their checks, start a run, show the results as they arrive, show
  the environment, and save the report as a file.
- **FR-008**: The test vault MUST hold a test extension that runs, inside a real extension frame, the checks that need
  one, and reports each result to the app. If the frame does not start, the report MUST say so and why, and the app's own
  checks MUST still run.
- **FR-009**: The app's own checks MUST cover what the extension cannot reach: the platform's capabilities, files at the
  operating system's own file calls, the media server, the encryption test vectors and the memory of the app. The steps of
  the platform probe MUST move into the suite.
- **FR-010**: A report MUST hold, per check, its name, suite, outcome, duration and detail, and for a failure what was
  tried and what was seen. Per run it MUST hold the start and end, a summary, and the environment: operating system and
  version, web view and version, app version, device model, memory and free space. It MUST exist as a file for programs
  and as text for people.
- **FR-011**: The self-test MUST write its steps to the existing diagnostic log (spec 098) and MUST NOT keep a log of its
  own. The report MUST carry the lines of that log from the run. A run MAY raise the log level for its duration and MUST
  restore it afterwards.
- **FR-012**: A failed check MUST record what helps to follow it up without running it again: for a refused request the
  status and the policy violation seen, for a file the operation and the system's error, for a stalled step where it
  stopped.
- **FR-013**: A measurement MUST be reported as a value with the target of its specification beside it. It MUST count as
  passed or failed only on a device marked as a reference device; otherwise it is information.
- **FR-014**: A run MUST be startable without the screen, from a command line and over a debugging bridge, MUST end with a
  status that says whether every check passed, and MUST write its report to a known place. A script MUST run a list of
  devices in a row, run every device even if one fails, and collect the reports into one table.
- **FR-015**: A run MUST leave no files of its own behind (files made for the checks are removed, also after an
  interruption at the next start) and MUST restore the test vault to its known state.
- **FR-016**: A run started from outside MUST be refused for the same reasons as one started on the page (not in developer
  mode, not in the test vault, another run in progress).
- **FR-017**: The self-test MUST NOT send a report or anything else off the device by itself. A report leaves the device
  only when a person saves and sends it.

### Key Entities

- **Test vault**: The vault file built for tests: known entries and settings, a published passphrase and fingerprint, a
  test extension installed, never synced, linked or shared.
- **Suite**: A named group of checks (for example the platform checks, the file streams) that can be run alone.
- **Check**: One thing the self-test verifies; ends passed, failed, skipped or not applicable, or is a measurement.
- **Measurement**: A check whose result is a value; judged against a target only on a reference device.
- **Reference device**: A device the maintainers mark as the yardstick for measurements.
- **Test extension**: The extension in the test vault that runs the checks needing a real extension frame.
- **Run and report**: One execution of the suites, and its structured result with the environment and the log lines.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: On a device with the test vault open and developer mode on, a person starts a full run and has a complete
  report on the page and as a file without touching the device again, within 15 minutes on a reference device.
- **SC-002**: For each of a fixed list of faults introduced on purpose (a policy that blocks the frame, a file that cannot
  be opened, a stalled step), the report names the failing check and a cause that matches the fault; for all of them,
  without running the check again.
- **SC-003**: In a personal vault, starting the self-test runs no check, and the vault file is byte for byte the same
  before and after the attempt.
- **SC-004**: The test vault opens on Linux, macOS, Windows and Android with the published passphrase, holds exactly the
  documented entries, and opens no connection for sync, linking or sharing.
- **SC-005**: A maintainer runs a list of at least four devices (one per system) from one command; every device is run,
  one table lists each check per device, and no step needs the screen after the start.
- **SC-006**: A person who has not seen the project opens the test vault, switches on developer mode, runs the suite and
  saves the report within 10 minutes, following the steps the app shows.
- **SC-007**: Every report holds the environment fields of FR-010 and the log lines of the run, in every run.
- **SC-008**: The same slow measurement fails the check on a reference device and only informs on any other device.

## Assumptions

- The first suites are the checks of the platform probe and the file streams of spec 109; later specs add suites. This
  spec fixes the framework, the test vault, the test extension, the page and the fleet run.
- The test vault is installed or imported like any vault file; no new way to open a vault is needed. Its passphrase is
  published on purpose and protects nothing.
- Developer mode stays a setting of the device (spec 017 US12); the test vault is an additional requirement and not a
  second developer switch.
- The test extension is signed and installed in the test vault through the normal extension install, so the vault is
  disposable and the extension trust model does not change.
- Reports stay on the device until a person saves and shares them; there is no upload (FR-017).
- The marking of a reference device is a choice of the maintainers on their devices, made on the developer page.
- The CI end-to-end harness (Linux and Android emulator) stays as it is; this suite adds real-hardware runs on systems the
  harness does not drive (Windows, macOS) and on physical phones.
- Recognition by the published identity and fingerprint means a changed test vault stops being one; the run then refuses
  as in any other vault (FR-002), and the person opens a fresh copy.
- A vault lock ends the process (ADR 0003), so a run in progress ends with it.
- Reports and the diagnostic log of the test vault contain device details (system, model, paths of the device) on
  purpose; the personal-data guarantee rests on the test vault holding none.
