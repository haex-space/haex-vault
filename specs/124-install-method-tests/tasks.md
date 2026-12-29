# Tasks: Every install method tested, every release

**Input**: Design documents from `specs/124-install-method-tests/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: This feature consists of tests. The probes are the tests of the install methods; the one piece of logic of
its own, `check-install-methods.py`, gets a unit test (plan, Testing).

**Organization**: by user story. The order follows the plan's delivery (PR A-H): US2 (downloads) comes first although
US1 and US4 share its priority, because it builds directly on #1462 and needs no other repository; US1 needs the
server, US4 needs US1 and US3.

**Repositories**: paths without prefix are haex-vault. `ansible:` is `haexhub/ansible`, `tap:` is
`haex-space/homebrew-vault`, `site:` is `haex-space/haex-space`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1-US5 from spec.md

---

## Phase 1: Setup

**Purpose**: the hotfix this spec starts from.

- [x] T001 Merge #1462 (rpath, ALSA, `linux-install` job, 3.2.3) and tag `v3.2.3` on the merge commit after main's CI
      is green (README "Releases"); confirm the release run's `Install and start` jobs passed and the v3.2.3 rpm starts
      in `fedora:43` with `scripts/ci/linux-install-probe.sh` (quickstart L1)

---

## Phase 2: Foundational (PR A)

**Purpose**: the one description of the install methods, its check, the shared version script and the reusable test
workflow every story adds to.

**⚠️ CRITICAL**: no user story work before this phase is merged.

- [x] T002 [P] Add `scripts/ci/app-version.sh` (prints the version; fails naming both values when
      `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml` disagree; `--tag <ref>` also fails when the tag is not
      `v<version>`), and replace the three copies in `.github/workflows/release.yml` (`guard`),
      `.github/workflows/desktop-release.yml` (`version`) and `.github/workflows/android-release.yml` ("Read the app
      version") with calls to it (research R10)
- [x] T003 [P] Copy `specs/124-install-method-tests/contracts/install-methods.schema.json` to
      `packaging/install-methods.schema.json` and write `packaging/install-methods.json`. A method enters the file
      together with its test (FR-016 holds at every step): PR A has `deb`, `rpm`, `appimage`; PR B adds
      `windows-setup`, `windows-msi`, `dmg`; PR C `apk`; PR F `apt`, `dnf`, `zypper`, `pacman` (commands taken
      programmatically from `site: app/composables/useInstallMethods.ts`, `arch=amd64` only, FR-010) and `homebrew`
      (`brewCmd`, `brew upgrade --cask haex-vault` from `site: app/pages/install/index.vue`). File patterns
      `haexvault-{version}-linux-x86_64.deb` etc., `candidate` replacements per contracts/candidate-channel.md,
      systems per data-model.md; a system may restrict the method's files (`files`)
- [x] T004 Write `scripts/ci/check-install-methods.py`: validate `packaging/install-methods.json` against the schema;
      "`id` unique; every `download` file pattern matches a file name the release produces"; "Every `candidate.from`
      occurs in `commands.install`"; "Commands name only `amd64` / `x86_64`"; every method and system has a job in
      `.github/workflows/install-tests.yml` and no job runs a method that is not in the file (FR-016). Each failure
      names the method and system
- [x] T005 [P] Write `scripts/ci/test_check_install_methods.py` (unittest, like `scripts/ci/test_check_docs.py`): one
      case per rule of T004 with a broken copy of the file, plus the real file passing
- [x] T006 Create the reusable `.github/workflows/install-tests.yml` (`workflow_call`, input `part`:
      `downloads|candidate|published`, input `version`) with a first job that reads `packaging/install-methods.json`
      and emits the matrix per part (methods of kind `download` for `downloads`; `repository` and `homebrew` for the
      others)
- [x] T007 Add `python3 scripts/ci/check-install-methods.py` to the "Documentation consistency" job of
      `.github/workflows/ci.yml` (next to `check-docs.py`); the existing unittest step picks up T005

**Checkpoint**: the methods file exists, is checked in CI, and the test workflow can be called.

---

## Phase 3: User Story 2 - Direct downloads start on every platform (Priority: P1) 🎯 MVP

**Goal**: every published file is installed the normal way on a clean system of its platform and started (FR-001 to
FR-004, FR-017).

**Independent Test**: a `Desktop release` run on a pull request that touches packaging runs every download test green;
quickstart L1 and R2.

### Linux (PR A)

- [x] T008 [US2] Move the job `linux-install` from `.github/workflows/desktop-release.yml` into the `downloads` part of
      `.github/workflows/install-tests.yml`, matrix from the methods `deb`, `rpm`, `appimage` and their systems (no
      hard-coded image list left); `desktop-release.yml` calls `install-tests.yml` with `part: downloads` after `build`
- [x] T009 [US2] Rerun the T008 jobs on the PR and check every system of `deb`, `rpm`, `appimage` passes

### Windows and macOS (PR B)

- [x] T010 [P] [US2] Write `scripts/ci/windows-install-probe.ps1` per contracts/install-probes.md: `.exe` with `/S`,
      `.msi` with `msiexec /i … /qn /l*v`, find the program through the uninstall registry entry, start check
      (`--mcp-agent`, stderr redirected, 60 s, expect "missing the agent's slug"), uninstall, require program and entry
      gone; print install log and observations on failure
- [x] T011 [P] [US2] Write `scripts/ci/macos-install-probe.sh --dmg` per contracts/install-probes.md: `hdiutil attach`,
      copy `HaexVault.app` into a fresh folder, detach, report and remove `com.apple.quarantine`, start check on
      `HaexVault.app/Contents/MacOS/haex`; the x86_64 file through `arch -x86_64` (install Rosetta 2 with
      `softwareupdate --install-rosetta --agree-to-license` when missing), print which machine ran it
- [x] T012 [US2] Add the methods `windows-setup`, `windows-msi` (runner `windows-latest`) and `dmg` to `packaging/install-methods.json` (remove their files from `NOT_YET_TESTED`) (`macos-latest`,
      the x86_64 file with `emulation: rosetta`) to the `downloads` part of `.github/workflows/install-tests.yml`,
      downloading the artifacts `haex-desktop-windows-x86_64`, `haex-desktop-macos-aarch64`,
      `haex-desktop-macos-x86_64`
- [x] T013 [US2] Confirm on the PR's run that the Windows start check sees "missing the agent's slug" through the
      redirected stderr (research R4); if not, switch T010 to the exit-code fallback described there and note it in
      research.md R4

### Android (PR C)

- [x] T014 [P] [US2] Write `scripts/ci/android-install-probe.sh <apk> [--update-from <previous.apk>]` per
      contracts/install-probes.md: uninstall, optional previous install, `adb install -r`, update check
      (`versionName`, `firstInstallTime` < `lastUpdateTime`), `am start -W -n space.haex.vault/.MainActivity`, process
      alive after 15 s, no `FATAL EXCEPTION` for the package in logcat, print the ABI it ran under; logcat saved as
      failure material
- [x] T015 [US2] Add the method `apk` to `packaging/install-methods.json` (remove its files from `NOT_YET_TESTED` in `scripts/ci/check-install-methods.py`) and to the `downloads` part of `.github/workflows/install-tests.yml`: one job on
      `ubuntu-24.04` with the emulator setup of `ci.yml` "Android end-to-end" (KVM, AVD snapshot cache key, x86_64 API
      35), artifact `haex-android-release`, both APKs, `--update-from` the latest release's APK of the same ABI
      (`gh release download --pattern`), skipped with a printed notice when no earlier release has that file
- [x] T016 (no image starts it fully, see research R5) [US2] Confirm on the run that the arm64 APK installs and starts on the x86_64 emulator (research R5); if
      the image does not translate arm64, record it in research.md R5 and choose a system image that does
- [x] T017 [US2] In `.github/workflows/release.yml`, make `publish` need the `downloads` part (`install-tests.yml`)
      besides `ci`, `desktop`, `android`; `android-release.yml` gets the same PR path trigger as `desktop-release.yml`
      for its own files and the Android probe

**Checkpoint**: no file is published unless it installed and started on every system of its method.

---

## Phase 4: User Story 1 - Linux users install from the repository of their distribution (Priority: P1)

**Goal**: APT, DNF, Zypper and Pacman serve every release, signed, with a candidate channel (FR-005 to FR-008,
FR-010).

**Independent Test**: quickstart L2 against the stable channel; the role's container test against a fixed release.

### Server role (PR D, `haexhub/ansible`)

- [x] T018 [P] [US1] `ansible: roles/haex-vault-package-repo/defaults/main.yml`: `apt.architectures: [amd64]`,
      `rpm.architectures: [x86_64]`, `arch.architectures: [x86_64]`; add `candidate.enabled: true`
- [x] T019 [US1] `ansible: roles/haex-vault-package-repo/templates/sync.sh.j2`: turn today's body into
      `sync_channel <channel> <release-json> <state-file>` called for `stable` (`releases/latest`, `.last-tag`) and
      `candidate` (newest `prerelease: true` above stable, `.last-candidate-tag`), publishing to the addresses of
      contracts/candidate-channel.md (aptly distribution `candidate`, `public/rpm/candidate`,
      `public/arch/candidate/<arch>`); the state file written last
- [x] T020 [US1] Same file: find the deb by `*-linux-x86_64.deb` (and the arch by the release's platform suffix),
      add `[libasound2t64]=alsa-lib` and `[libasound2]=alsa-lib` to `DEB_TO_ARCH_DEP`; keep the DEP-11 step for both
      channels
- [x] T021 [P] [US1] `ansible: roles/haex-vault-package-repo/tests/`: build the image, run one sync against a fixed
      release JSON with the v3.2.3 files, assert the three stable metadata files name 3.2.3 and every signature
      verifies with the public key; run it again with a prerelease JSON for the candidate channel
- [x] T022 [US1] Operator: deploy with `ansible-playbook haex.space.play.yml --tags haex-vault-package-repo`; check
      `https://{apt,rpm,arch}.haex.space/pubkey.gpg` answer and `gpg --show-keys` prints `92B1 6ADF … D4EA`

### Repository tests (PR F, haex-vault)

- [x] T023 [US1] Extend `scripts/ci/linux-install-probe.sh` with the method mode of contracts/install-probes.md
      (`--method <id> --channel stable|candidate [--update-from <version>] <install-methods.json>`): run
      `commands.install` (candidate replacements applied), check the installed version, `ldd`, start check; with
      `--update-from` install that version pinned from stable first, then `commands.update`; Pacman: check the
      imported key's fingerprint equals the one in the commands
- [x] T024 [P] [US1] Write `scripts/ci/install_channel.py wait <method> <channel> <version> <minutes>` per
      contracts/candidate-channel.md "How the tests see that a channel serves a version": poll every 30 s, on timeout
      fail and print what each address served
- [x] T025 [US1] Add the methods `apt`, `dnf`, `zypper`, `pacman` to `packaging/install-methods.json`, and the `candidate` and `published` parts for them (with the parts in `scripts/ci/install_test_matrix.py`) to
      `.github/workflows/install-tests.yml`: wait (T024, 20 / 60 min), then the probe in method mode with update from
      the latest stable version (skipped with a notice when stable offers nothing older, the first release after T022)

**Checkpoint**: quickstart L2 passes against the stable channel.

---

## Phase 5: User Story 3 - macOS users install with Homebrew (Priority: P2)

**Goal**: the cask names every release and installs it (FR-009).

**Independent Test**: `macos-install-probe.sh --cask` against the tap's current cask passes on Apple Silicon and under
Rosetta.

### Tap (PR E, `haex-space/homebrew-vault`)

- [x] T026 [US3] `tap: scripts/render-cask.sh <version> <arm-sha> <intel-sha>`: writes `Casks/haex-vault.rb` with
      `url "https://github.com/haex-space/haex-vault/releases/download/v#{version}/haexvault-#{version}-macos-#{arch}.dmg"`
      (`aarch64` / `x86_64`), `app "HaexVault.app"`, `name "HaexVault"`, the `zap` paths of `space.haex.vault`
- [x] T027 [US3] `tap: .github/workflows/sync-cask.yml`: asset patterns `-macos-aarch64.dmg` / `-macos-x86_64.dmg`,
      rewrite through T026, keep cron, keep `workflow_dispatch`; dispatch it once by hand and check
      `Casks/haex-vault.rb` names the latest release

### Homebrew tests (PR F, haex-vault)

- [x] T028 [US3] Extend `scripts/ci/macos-install-probe.sh` with `--cask <file> [--update-from <version>]` per
      contracts/install-probes.md (local tap via `brew tap-new`, `brew install --cask`, quarantine reported and
      removed, start check; update via `brew upgrade --cask haex-vault`)
- [x] T029 [US3] Add the method `homebrew` to `packaging/install-methods.json` and to the `candidate` part (cask rendered with `tap: scripts/render-cask.sh` from the
      tap's `main` for the candidate's `.dmg` SHA-256) and the `published` part (the page's commands unchanged, after
      the tap names the version) of `.github/workflows/install-tests.yml`, on Apple Silicon and with
      `emulation: rosetta`

**Checkpoint**: the cask is current and installs.

---

## Phase 6: User Story 4 - A release is visible only when every method works (Priority: P1)

**Goal**: prerelease → candidate tests → promote → published check (FR-011 to FR-014, research R7).

**Independent Test**: quickstart R1 on a real release; R2 on a throwaway PR.

- [x] T030 [US4] `.github/workflows/release.yml` `guard`: fail before any build when the secret
      `HOMEBREW_TAP_DISPATCH_TOKEN` is missing, naming it (FR-014)
- [x] T031 [US4] `.github/workflows/release.yml` `publish`: attach `packaging/install-methods.json` as
      `install-methods.json` (expected file count 12), create the release with `--prerelease` and publish it as a
      prerelease (`gh release edit --draft=false --prerelease`)
- [x] T032 [US4] `.github/workflows/release.yml`: job `candidate-tests` calling `install-tests.yml` with
      `part: candidate`, then job `promote` (`gh release edit "$TAG" --prerelease=false --latest`, then `gh workflow
run sync-cask.yml -R haex-space/homebrew-vault` with `HOMEBREW_TAP_DISPATCH_TOKEN`), then `published-tests`
      with `part: published`; failure messages name method, system and observation (FR-012)
- [x] T033 [US4] Update the header comment of `.github/workflows/release.yml` and README "Releases" with the new order,
      what a failure in each part means, and what to do after a failure in `published` (a fix release),
      research R7
- [x] T034 [US4] Run quickstart R2 (throwaway PR without the ALSA dependency, expect "Ubuntu 24.04, deb" to fail
      naming `libasound.so.2`), then close the PR and delete its branch
      - Done 2026-12-29 (run https://github.com/haex-space/haex-vault/actions/runs/52528468478, attempt 2, PR 1661):
        the deb jobs on Ubuntu 24.04 and Debian 13 failed with `libasound.so.2 => not found`; rpm, AppImage and
        Windows passed. The two dmg jobs got no hosted macOS runner and were cancelled, which R2 does not depend on

**Checkpoint**: a release reaches users only through the gate.

---

## Phase 7: User Story 5 - The page shows exactly what the tests ran (Priority: P2)

**Goal**: the install page reads its commands from the release's `install-methods.json` (FR-015, FR-016).

**Independent Test**: quickstart L3; every snippet on https://haex.space/de/install equals the latest release's file.

- [x] T035 [US5] `site: server/api/releases/install-methods.get.ts`: serve the `install-methods.json` of the latest
      stable release, read from the release's download address on GitHub (`server/utils/install-methods.ts`, kept for
      5 minutes); ignore a file whose `version` is not 1 and answer with the last good copy (held in memory only).
      Changed from the plan's release mirror: downloads go through GitHub on purpose, so the server stores no release
      files, and the mirror was removed from the website (haex-space PR 91)
- [x] T036 [US5] `site: app/composables/useInstallMethods.ts` and `app/pages/install/index.vue`: take snippets,
      update commands and the brew commands from that route by method `id`; texts stay in
      `i18n/locales/*/installMethods.json`; no hard-coded snippet is left (haex-space PR 90, live with website 1.15.0)
- [x] T037 [P] [US5] `site: tests/install-methods.test.ts`: the last good copy stays for a file with an unknown
      `version`, and the page and its composable hold no install command of their own. There is no test that renders
      the page; the rendered commands were compared on the live page instead (quickstart L3, T038)

**Checkpoint**: page and tests read the same file.

---

## Phase 8: Polish & Cross-Cutting

- [x] T038 Run quickstart L1-L3 and R1 on the first release after PR F and G, and record the run's address in this
      file
      - R1: release v3.3.1, https://github.com/haex-space/haex-vault/actions/runs/52090799211, green in attempt 4:
        download, candidate and published tests passed and the release became Latest (2026-12-28). L1 and L2 ran as
        the download and published jobs of that run (same probe scripts), not again by hand; `apt.haex.space/pubkey.gpg`
        has the fingerprint the page shows
      - L3, 2026-12-29: `check-install-methods.py` passes and fails for a method without systems; the apt, dnf,
        zypper, pacman and Homebrew commands on https://haex.space/de/install equal those of v3.3.1
- [ ] T039 [P] Quickstart M1 on real machines (Fedora workstation, Ubuntu desktop, Windows 11, Apple Silicon Mac,
      Android phone), noting the time to a running app (SC-002)
- [x] T040 [P] Set spec.md `Status` to Done once T038 passed; update `research.md` R4/R5 with what the first runs
      showed

---

## Dependencies & Execution Order

- Phase 1 (T001) → Phase 2 (PR A) → everything else.
- US2 (Phase 3): needs only Phase 2. PR B (T010-T013) and PR C (T014-T017) are independent of each other.
- US1 (Phase 4): T018-T022 (ansible) independent of haex-vault work; T023-T025 need T022 deployed.
- US3 (Phase 5): T026-T027 (tap) independent; T028-T029 need T027.
- US4 (Phase 6): needs US2 (T017), US1 (T025), US3 (T029) and the secret.
- US5 (Phase 7): needs one release carrying `install-methods.json` (T031 released).
- Polish after US4 and US5.

### Parallel opportunities

- Phase 2: T002, T003, T005 together.
- US2: T010, T011, T014 (three probes, three files) together.
- Across repositories: PR D (T018-T022) and PR E (T026-T027) can be built while PR B and C are in review.

## Implementation Strategy

MVP = Phase 1-3: every file that is downloaded from the page is proven to install and start before it is published.
This alone would have stopped v3.2.2. Then US1 and US3 bring the repositories and the cask back, US4 gates them, US5
removes the second copy of the commands.
