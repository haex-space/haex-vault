# Feature Specification: Reliable main CI

**Feature Branch**: `fix/main-ci`

**Created**: 2026-12-10

**Status**: Implemented (a recorded full run, T005, is open)

**Input**: User description: "die letzten main merges sind immer alle gescheitert. bitte fixe die ursachen dafür"; clarification: all tests, including Android and platform checks, must still run after documentation-only merges.

## User Scenarios & Testing

### User Story 1 - Main merges receive a trustworthy full result (Priority: P1)

As a maintainer, I want all existing checks to run on every push to `main`, including documentation-only changes, and to pass reliably when the change is sound. Pull requests run the quick checks; the heavy suites run on a pull request on request (FR-011).

**Why this priority**: Recent main pushes were marked failed by Android scenarios whose failures are consistent with a cached emulator clock being hours behind the CI runner. Skipping the suites would hide the failure rather than fix it.

**Independent Test**: Run the existing full CI workflow for a documentation-only push and verify that Android, Rust, desktop end-to-end and platform checks all execute and report their real outcomes.

**Acceptance Scenarios**:

1. **Given** a documentation-only pull request or push to `main`, **When** CI runs, **Then** Android, end-to-end, Rust and platform checks still execute.
2. **Given** the Android end-to-end runner restores a cached emulator snapshot, **When** a test scenario signs a time-limited request, **Then** the emulator and CI host use synchronized wall clocks and the request is accepted.
3. **Given** a repository-controlled defect causes a CI check to fail, **When** the defect is fixed, **Then** a focused regression check covers the same failure path and the original CI scenarios pass.

### User Story 2 - CI failures retain actionable evidence (Priority: P2)

As a maintainer, I want failing checks to retain useful diagnostics, so I can tell product regressions from runner or test-harness failures.

**Why this priority**: Current failures include Android scenarios that fail again on retry, plus isolated hosted-runner and package-mirror failures.

**Independent Test**: Review the failure artifact and job summary for a focused failing check; it identifies the failed scenario or setup step and preserves its relevant logs.

**Acceptance Scenarios**:

1. **Given** an Android scenario fails, **When** CI finishes, **Then** its failure material identifies the device, failed step and underlying error.
2. **Given** a hosted runner disconnects or a package mirror stalls, **When** CI finishes, **Then** the job remains visibly failed with the runner or setup error; it is not silently skipped or treated as passed.

### Edge Cases

- The cached emulator clock is hours behind the host after restoring a snapshot.
- The Android clock cannot be corrected or remains outside the allowed drift after correction.
- An Android scenario has an expired signed request or a remote-storage authorization failure.
- A hosted runner disconnects independently of repository code.

## Requirements

### Functional Requirements

- **FR-001**: CI MUST run the full current check set on every push to `main`, manual run and release run, including documentation-only changes. A pull request is not required to run the full set; what it runs is defined by FR-009 and FR-011.
- **FR-002**: The Android end-to-end environment MUST use a wall clock aligned with the CI host before tests begin.
- **FR-003**: The Android end-to-end runner MUST verify clock alignment and fail with a clear setup error if it cannot establish it.
- **FR-004**: Repository-controlled causes of repeated main-branch failures MUST be fixed at the failing code, test or setup boundary.
- **FR-005**: A fix for a reproducible failure MUST include a regression check at a seam that exercises the failure pattern.
- **FR-006**: CI MUST preserve failure artifacts and distinguish test failures from setup timeouts and runner failures.
- **FR-007**: On a push to `main`, manual run or release run, CI MUST NOT pass a required check by skipping its tests or by
  converting a reproducible test failure into a warning. On a pull request, a heavy suite deferred by FR-009 or FR-011 may be
  skipped; its check MUST then say that the suite did not run. A suite that does run MUST NOT turn a reproducible failure
  into a warning.
- **FR-009**: The Windows and macOS platform probes MUST run on every push to `main`, manual run and release run. A pull request with the label `full-ci` (FR-011) runs them only when it changes the files they exercise (files, extensions, agent browser, voice, platform layer, probe scripts, crate manifest and build inputs, the probe workflow `platform-probes.yml`) or a platform-specific `cfg`; without the label, and otherwise, they are skipped. Reason: they compile the crate in the release profile on slow runners and took one to three hours per pull request.
- **FR-010**: The drives and stream tests of a platform probe MUST compile the crate's tests once (one `cargo test` invocation), before clippy.
- **FR-011**: A pull request MUST run the heavy suites (desktop end-to-end, Android end-to-end, every platform probe) only when it carries the label `full-ci`; without it, it runs the quick checks (documentation, frontend build, Rust checks, Android build and clippy) and the required check names `End-to-end suite` and `Android` still report. Without the label, a pull request that changes code runs a smoke run of five end-to-end scenarios (`e2e-smoke`, issue #1336), which the required check `End-to-end suite` needs to pass. Pushes to `main`, manual runs and release runs MUST always run everything, and Dependabot's pull requests count as labelled. Reason: the hosted runners are shared by all open pull requests (about five macOS jobs at once), so unconditional heavy suites left every pull request waiting for hours; the label lets the maintainer choose which pull request gets the runners.
- **FR-008**: Existing full-suite coverage and branch-protection check names MUST remain in place.

### Key Entities

- **Main CI run**: The full validation run associated with a pushed revision of `main`.
- **Failure material**: The scenario report, logs and device state needed to reproduce and diagnose a failed test.
- **Emulator clock drift**: The difference between the Android test device's wall clock and the CI host's wall clock.

## Success Criteria

### Measurable Outcomes

- **SC-001**: Every push to `main` executes the full current check set, documentation-only changes included. A pull request executes the quick checks (with the end-to-end smoke run of FR-011) and, with the label `full-ci` (FR-011), the heavy suites; even then the Windows and macOS platform probes run only when the pull request touches what they exercise (FR-009).
- **SC-002**: Before Android scenarios start, the emulator wall clock is within five seconds of the CI host clock.
- **SC-003**: The Android scenarios that previously failed with expired Blossom authorization and storage authorization pass with synchronized clocks.
- **SC-004**: The resulting full CI run completes with every required job successful.

## Assumptions

- All suites currently required by `.github/workflows/ci.yml` are intended to remain required for `main` merges.
- The cached emulator snapshot retains an old wall clock: its Android logcat timestamps were about 13 hours behind the runner timestamps in the failed run.
- The Android Blossom test server correctly rejects signatures expired against its own current clock; the Android client signs against the emulator clock.
- Isolated GitHub-hosted runner outages remain visible failures; this work will not weaken or remove checks to mask them.
