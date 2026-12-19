# Feature Specification: Every install method tested, every release

**Feature Branch**: `docs/124-install-method-tests`

**Created**: 2026-12-19

**Status**: Draft

**Input**: User description (operator, 2026-12-19): "auf fedora kann ich haex-vault nicht installieren: haex: error
while loading shared libraries: libsherpa-onnx-c-api.so … ich möchte gerne alle installationsmethoden für jede
plattform mit entsprechenden tests abgesichert haben: https://haex.space/de/install". Decided the same day: the release
rebuilds, signs and publishes the APT, RPM and Pacman repositories every time; the release updates the Homebrew cask
every time; the Linux rpath fault is fixed first in its own pull request (#1462, version 3.2.3).

## Background

The install page (repository `haex-space/haex-space`, page `app/pages/install/index.vue`, Linux snippets in
`app/composables/useInstallMethods.ts`) offers these ways to install HaexVault:

| Platform | Method on the page                                                                            | State on 2026-12-19                                                                                |
| -------- | --------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Linux    | APT repository `apt.haex.space` (Debian, Ubuntu), plus `.deb` download                        | repository serves nothing (TLS "unrecognized name", `pubkey.gpg` 404); the `.deb` did not start    |
| Linux    | RPM repository `rpm.haex.space` with DNF (Fedora) and Zypper (openSUSE), plus `.rpm` download | repository serves nothing; the `.rpm` did not start                                                |
| Linux    | Pacman repository `arch.haex.space` (Arch)                                                    | repository serves nothing; no Arch package is built at all                                         |
| Linux    | AppImage download                                                                             | starts                                                                                             |
| macOS    | Homebrew cask (`brew tap haex-space/vault`, `brew install --cask haex-vault`)                 | cask still names the legacy 2.17.0 and a download address that answers 404                         |
| macOS    | `.dmg` download, Apple Silicon and Intel                                                      | not tested beyond the build                                                                        |
| Windows  | `.exe` (setup program) and `.msi` downloads                                                   | not tested beyond the build                                                                        |
| Android  | `.apk` downloads, arm64 and x86_64                                                            | x86_64 runs in the end-to-end suite as a debug build; the published, signed APKs are not installed |

Four findings shape this spec:

- **A build that succeeds is not an install that works.** v3.2.2 carried the speech libraries in the deb and the rpm,
  and the release check confirmed the files were there. The program still could not find them, so every deb and rpm
  user hit "error while loading shared libraries" at the first start. Only installing the package on a clean system
  and starting the program shows that.
- **Three of four Linux methods on the page are dead.** No pipeline ever filled the three repositories, not even the
  legacy app's. A visitor who follows the recommended Linux instructions gets an error before anything is installed.
- **The Homebrew cask is stale.** It still installs the legacy app's file name and version, which no longer exists.
- **The page and the release do not share one description.** The commands on the page are typed into the website; no
  test runs them, so a change on either side breaks the instructions without anyone noticing.

The deb, rpm and AppImage container test from #1462 (`scripts/ci/linux-install-probe.sh`, job `linux-install` in
`desktop-release.yml`) is the starting point: it installs each Linux file with the system's package manager in a fresh
container and starts the program without a window.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Linux users install from the repository of their distribution (Priority: P1)

A person on Ubuntu, Debian, Fedora, openSUSE or Arch copies the commands for their package manager from the install
page, runs them, and HaexVault installs, starts, and later updates with the system's normal update command.

**Why this priority**: Linux is the platform the fault was reported on, and the repositories are the method the page
recommends for it. Today all of them fail before installing anything.

**Independent Test**: In a fresh container of each named distribution, run the page's commands for that distribution
unchanged against the repository of the release under test, then start the program; then install the previous
release from the repository and run the page's update command.

**Acceptance Scenarios**:

1. **Given** a fresh Ubuntu 24.04 or Debian 13 system, **When** the person runs the page's APT commands, **Then** the
   repository key is trusted, the package installs with every library it needs, and HaexVault starts.
2. **Given** a fresh Fedora system, **When** the person runs the page's DNF commands, **Then** the repository and its
   key are accepted with signature checks on, the package installs, and HaexVault starts.
3. **Given** a fresh openSUSE Tumbleweed system, **When** the person runs the page's Zypper commands, **Then** the
   package installs with signature checks on and HaexVault starts.
4. **Given** a fresh Arch system, **When** the person runs the page's Pacman commands, **Then** the key the page names
   by fingerprint is the key that signed the repository, the package installs, and HaexVault starts.
5. **Given** the previous release installed from the repository, **When** the person runs the page's update command,
   **Then** the new release replaces it and starts.

---

### User Story 2 - Direct downloads start on every platform (Priority: P1)

A person who downloads a file from the install page, or from the release page, can install it in the way that is
normal for that file on their system and start HaexVault.

**Why this priority**: The direct downloads are the only method on Windows and the fallback everywhere else. v3.2.2
shows that a file can be built, published and still never start.

**Independent Test**: For each published file, take a clean system of the platform it is meant for, install the file
the normal way without any developer tool installed, and start the program.

**Acceptance Scenarios**:

1. **Given** a clean Linux system of each distribution named on the page, **When** the person installs the `.deb` or
   `.rpm` with the system's package manager, or runs the AppImage, **Then** HaexVault starts.
2. **Given** a clean Windows system without developer tools, **When** the person runs the `.exe` setup program or
   installs the `.msi`, **Then** HaexVault is installed, starts, and can be uninstalled again.
3. **Given** an Apple Silicon Mac and an Intel Mac, **When** the person opens the matching `.dmg` and copies the app
   into Applications, **Then** HaexVault starts.
4. **Given** an Android device of each architecture offered, **When** the person installs the signed `.apk`, **Then**
   the app installs, starts, and an installed previous release accepts it as an update.

---

### User Story 3 - macOS users install with Homebrew (Priority: P2)

A person on a Mac runs the two Homebrew commands from the page and gets the current release, and the page's update
command brings later releases.

**Why this priority**: Homebrew is the recommended macOS method on the page, but the direct `.dmg` already works as a
fallback.

**Independent Test**: On a clean Mac runner, tap the repository and install the cask exactly as the page says, start
the app, then check that the cask names the release under test.

**Acceptance Scenarios**:

1. **Given** a Mac without the tap, **When** the person runs the page's Homebrew commands, **Then** the current release
   installs and starts on Apple Silicon and on Intel.
2. **Given** a new release, **When** it is published, **Then** the cask names its version and the checksums of its
   files without anyone editing the cask by hand.
3. **Given** the previous release installed through Homebrew, **When** the person runs the page's update command,
   **Then** the new release replaces it.

---

### User Story 4 - A release is visible only when every method works (Priority: P1)

The operator tags a release. The release reaches users through any method only after the tests of every method on the
page have passed against what users will actually receive; if one fails, users keep getting the previous release
through every method.

**Why this priority**: Without the gate, a broken method is found by users again, as with v3.2.2.

**Independent Test**: Break one method on purpose in a test release (for example a package without a needed
dependency) and check that no method serves the new version while the previous one stays available everywhere.

**Acceptance Scenarios**:

1. **Given** a tagged release whose Fedora install test fails, **When** the release run ends, **Then** the GitHub
   release is not published, the repositories and the cask still serve the previous release, and the run names the
   method, the system and the error.
2. **Given** a tagged release where every install test passes, **When** the release run ends, **Then** the GitHub
   release, the three repositories and the cask all serve the new version.
3. **Given** a failed run that was fixed by re-running only the failed jobs, **When** it passes, **Then** the release
   becomes visible without building again.

---

### User Story 5 - The page shows exactly what the tests ran (Priority: P2)

A visitor of the install page sees the commands and downloads that the release tests used; when the commands change on
one side, the other side changes with them or a check fails.

**Why this priority**: The tests protect users only if they run the page's commands; the page and the tests drifting
apart would bring back untested instructions.

**Independent Test**: Change one command in the shared description and check that both the page and the install test
use the new command; change a command on only one side and check that a check fails.

**Acceptance Scenarios**:

1. **Given** the shared description of the install commands, **When** the website is built, **Then** the page shows
   those commands for every method.
2. **Given** the same description, **When** the install tests run, **Then** they execute those commands unchanged,
   except for the address of the repository under test.
3. **Given** a method on the page that has no install test, **When** the checks run, **Then** they fail and name the
   method.

---

### Edge Cases

- A distribution renames a library package (Debian 13 and Ubuntu 24.04 renamed `libasound2` to `libasound2t64`): the
  install test on that distribution fails and names the missing library, instead of users finding out.
- The repository host is unreachable during the release: publication fails, nothing half-published is visible, and
  the previous release stays served.
- A person installed the legacy app 2.x from the old repository: the package name is the same (`haex-vault`), so the
  system update installs the new app; the new app's import of legacy vaults (spec 037) covers their data.
- The page's APT line names `arm64` today, but only x86_64 is built for Linux: the page names only architectures that
  are built and tested.
- A test runner is cancelled or a mirror is slow: the method's test is re-run; a cancelled test never counts as passed.
- The Intel `.dmg` and the arm64 `.apk` need a machine of that architecture: if no such machine is available to the
  tests, they run on an emulation that executes the same file, and the test says which one it used.
- The repository signing key or the Homebrew token is missing in the release run: the run fails before building,
  naming the missing secret.
- The nightly channel on the page has no builds today: it is out of scope here (see Assumptions).

## Requirements _(mandatory)_

### Functional Requirements

**Coverage**

- **FR-001**: Every install method on the install page MUST have an automated install test: APT on Ubuntu 24.04 and
  Debian 13, DNF on Fedora (current release), Zypper on openSUSE Tumbleweed, Pacman on Arch, the `.deb`, `.rpm` and
  AppImage downloads on those distributions, the Homebrew cask and the `.dmg` on Apple Silicon and Intel, the `.exe`
  and `.msi` on Windows, and each `.apk` on Android.
- **FR-002**: Each install test MUST start from a clean system of its platform without developer tools, install the
  way the page tells users to, and start the program; a test passes only if the program reached its own start code
  (not only the installer finishing).
- **FR-003**: Each Linux install test MUST additionally confirm that every library the program needs is found after
  installing, and name each missing one when it fails.
- **FR-004**: The Windows tests MUST also uninstall the program and confirm it is gone; the Android test MUST also
  install the new APK over the previous release as an update.
- **FR-005**: The repository and Homebrew tests MUST also update from the previous published release with the page's
  update command and start the result.

**Repositories and cask**

- **FR-006**: Every release MUST publish the APT repository (Debian and Ubuntu), the RPM repository (DNF and Zypper)
  and the Pacman repository (Arch) with the new version, signed with the project's repository key, at the addresses the
  page names.
- **FR-007**: The release MUST build an Arch package for the Pacman repository.
- **FR-008**: The key the page tells users to trust MUST be the key that signs the repositories; the Pacman fingerprint
  on the page MUST match it.
- **FR-009**: Every release MUST update the Homebrew cask in `haex-space/homebrew-vault` with the new version, the
  release's `.dmg` file names and their checksums.
- **FR-010**: The repositories and the page MUST name only the architectures the release builds and tests.

**Release gate**

- **FR-011**: A release MUST become visible through any method (GitHub release, repositories, cask) only after every
  install test has passed against the files and repositories users will receive.
- **FR-012**: When any install test fails, every method MUST keep serving the previous release, and the run MUST name
  the method, the system and what was observed.
- **FR-013**: Publication MUST be all or nothing across methods: a failure part-way through MUST NOT leave one method
  on the new release and another on the old one.
- **FR-014**: A release run MUST fail before building when a secret it needs to publish (repository signing key,
  repository upload access, Homebrew token) is missing, and name the secret.

**One source of truth**

- **FR-015**: The install commands (repository setup, install, update) MUST be kept in one shared description that
  both the install page and the install tests read.
- **FR-016**: A check MUST fail when the page offers a method that has no install test, or a test runs a command the
  page does not show.

**Pull requests**

- **FR-017**: A pull request that changes packaging, the program's library paths, the release workflows or the install
  tests MUST run the install tests of the downloads (FR-001 without the repositories and the cask) before merge.

### Key Entities

- **Install method**: one way the page offers (repository with package manager, download with platform), with its
  commands, the systems it is tested on, and its update command.
- **Install test**: one run of one method on one system; result passed, failed or cancelled, with what it observed.
- **Release candidate**: the files and repository contents of a tagged release before they become visible.
- **Repository key**: the key that signs the three Linux repositories; its fingerprint is shown on the page.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: 100 % of the install methods on the page have an install test that runs on every release (before
  #1462: none of the published files was ever installed by a test).
- **SC-002**: A person on each named distribution, on Windows, on macOS and on Android who follows the page from a
  clean system has HaexVault running within 10 minutes and without any error message.
- **SC-003**: No published release fails to start through any method on the page; a fault like v3.2.2's is caught
  before release in 100 % of cases where it appears on a tested system.
- **SC-004**: After every release, all three repositories and the cask serve the same version as the GitHub release
  within one hour of the tag's run finishing.
- **SC-005**: A release whose install test fails leaves 0 methods on the new version.

## Assumptions

- **Linux architectures**: only x86_64 is built for Linux today; the page and the repositories name only x86_64 until
  an arm64 Linux build exists (its own spec). The APT line's `arm64` is removed.
- **Hosting**: the three repository addresses stay where the page points; the operator provides the upload access and
  the repository signing key as release secrets. If the key behind the fingerprint on the page is no longer available,
  a new key is made and the page shows its fingerprint.
- **Distributions**: "current release" of Fedora means the newest stable one at the time of the plan; Ubuntu 24.04 is
  the oldest supported, because the build needs glibc 2.39 (as the page says).
- **Signing of downloads**: Windows and macOS installers stay unsigned (as today); their tests accept the warnings
  the systems show for unsigned files. Signing is not part of this spec.
- **iOS** is not offered on the page and not part of this spec (no Apple licence yet).
- **Nightly**: the page's nightly channel has no builds; making nightly builds and testing them is out of scope.
- **Not in scope**: new install methods (Flatpak, Snap, winget, F-Droid), app stores, the in-app updater.
- The legacy app 2.x and the new app share the package name `haex-vault`; updating a legacy install through the
  repository installs the new app, which can import legacy vaults (spec 037).
- The Linux deb, rpm and AppImage fix and their container test land first in #1462 and are extended here.
