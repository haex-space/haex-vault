# Research: Every install method tested, every release

Spec: [spec.md](spec.md). Read on 2026-12-19 against haex-vault `main` at `c0a78abaf` plus PR #1462, `haexhub/ansible`
at `b1fa98690`, `haex-space/homebrew-vault` `main`, `haex-space/haex-space` `main` at `0124023`.

## R1 What exists for the Linux repositories

**Finding**: The repositories are not missing; their server is. `haexhub/ansible` has the role
`roles/haex-vault-package-repo` (deployed by `haex.space.play.yml`, one-off `arch-package-repo-only.play.yml`). It runs
a container behind Traefik for `apt.`, `rpm.` and `arch.haex.space` that polls
`api.github.com/repos/haex-space/haex-vault/releases/latest` every 300 s (`templates/sync.sh.j2`) and

- adds the `.deb` files to an aptly repository and publishes it signed (`stable main`), with a DEP-11 AppStream catalog,
- signs the `.rpm` files (`rpm --addsign`), runs `createrepo_c --update` and signs `repomd.xml`,
- repackages the `.deb` as `haex-vault-<version>-1-<arch>.pkg.tar.zst` (`.PKGINFO` from a Debian→Arch dependency map,
  unmapped dependencies stop the sync), signs it and the database, `repo-add`.

All three sign with the key `92B16ADF139DF0D5BA0B2C8A7940193A39D0D4EA`, which is in `secrets/haex.space.yml` and is the
fingerprint the install page shows. On 2026-12-19 the server (`docker ps`, `~/apps`) has no such container and no app
directory: the role was not deployed again after the server's reinstallation (Ubuntu 26.04 per the inventory), so
Traefik has no route and answers with an unknown TLS name.

Three things in the role no longer fit the release:

1. The Arch step looks for `*_amd64.deb` in the release; the release names files `haexvault-<v>-linux-x86_64.deb`
   since spec 054, so no Arch package would be built.
2. `DEB_TO_ARCH_DEP` has no entry for `libasound2t64 | libasound2`, which #1462 adds to the deb: the sync would stop.
3. It advertises `arm64`/`aarch64`, which is not built (FR-010).

**Decision** (operator, 2026-12-19): repair and extend the role, keep it pull-based, keep the key on the server. No
signing key and no upload access go into GitHub.

**Alternatives**: build, sign and upload from the release workflow (the operator's first choice, made before the role
was known). Rejected by the operator: it moves the key into GitHub secrets and replaces working code.

## R2 How a release candidate reaches the repositories before it is visible

**Decision**: The release run publishes the GitHub release first as a **prerelease** (the candidate), then promotes it
to the latest release after every repository and Homebrew test passed.

- Everything that serves users follows "latest stable", which excludes prereleases: the role's sync
  (`releases/latest`), the tap's `sync-cask.yml` (`releases/latest`), and the website's `/api/releases/latest`
  (`release-storage.ts` keeps prereleases apart; nightly is a `nightly-` tag). A prerelease is therefore served by no
  install method on the page, which is what FR-011 asks for. The GitHub release list shows it labelled "Pre-release".
- The role gains a second channel built from the newest prerelease newer than the latest release: APT suite
  `candidate`, RPM path `/candidate/`, Pacman path `/candidate/$arch`. Same key, same build steps; the channel state is
  kept apart (`.last-candidate-tag`). Contract: [contracts/candidate-channel.md](contracts/candidate-channel.md).
- Promotion is one action (`gh release edit --prerelease=false --latest`), so every method switches from the same
  event (FR-013). The stable sync and the cask sync then take it over; the release run waits for them (R7).

**Alternatives**: a draft release (invisible to the anonymous API, the server would need a token with write access to
see drafts); uploading candidate files to the server (needs upload access in GitHub, rejected in R1); building the
candidate repositories in CI only for the test (then the test would not test the server's repositories).

## R3 What exists for Homebrew

**Finding**: `haex-space/homebrew-vault` has `.github/workflows/sync-cask.yml`: every 30 minutes it reads
`releases/latest`, downloads the `.dmg` files, writes version and SHA-256 into `Casks/haex-vault.rb` and pushes. Its last
run was 2026-09-19: GitHub disables scheduled workflows in a repository without activity for 60 days. The asset patterns
(`aarch64.*\.dmg`, `x64.*\.dmg`), the URL template (`Haex.Vault_<v>_<arch>.dmg`) and the app name (`Haex Vault.app`)
are the legacy app's; the release now names `haexvault-<v>-macos-aarch64.dmg` / `-macos-x86_64.dmg` and the bundle
`HaexVault.app`.

**Decision**: repair the cask and the workflow in the tap. The cask rewrite moves into a script in the tap
(`scripts/render-cask.sh <version> <arm-sha> <intel-sha>`), used by `sync-cask.yml` and by the release run's candidate
test, so the cask is written in one place. The release run starts `sync-cask.yml` after promotion with
`gh workflow run` (secret `HOMEBREW_TAP_DISPATCH_TOKEN`, a fine-grained token with only Actions: write on
`homebrew-vault`); the cron stays as a fallback.

**Alternatives**: the release run commits the cask itself (needs Contents: write on the tap, more than a dispatch);
cron only (stops after 60 quiet days, as it did).

## R4 Starting the program without a window, on every platform

**Decision**: the start check of #1462 everywhere: `haex --mcp-agent` without a slug runs `main` and ends at once with
"missing the agent's slug" (`src-tauri/src/mcp_server/helper.rs:82`); loader and missing-runtime errors happen before
`main` and never print it. It needs no display, no vault and no network, and works on the release builds (no feature
flag, unlike the platform probe, which needs `--features platform-probe`).

- Windows: the program is a GUI-subsystem executable; started from PowerShell with redirected standard error the
  handle is passed through `STARTUPINFO`, so the line arrives. Confirmed by the release run of v3.3.1 (Windows Server
  2025): the probe read the line from standard error, so no fallback on the exit code is needed.
- macOS: the binary inside the bundle, `HaexVault.app/Contents/MacOS/haex`.
- Android has no command line for the app: the probe starts the activity and requires the app's process to be alive
  after 15 s and no `FATAL EXCEPTION` for the package in logcat.

## R5 Machines for each file

| File                                   | Where it runs                                                                                                           | Why                                                                                                                                                                                             |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `.deb`, `.rpm`, AppImage, repositories | fresh containers on `ubuntu-24.04`: `ubuntu:24.04`, `debian:13`, `fedora:43`, `opensuse/tumbleweed`, `archlinux:latest` | the distribution's own package manager resolves the declared dependencies, as on a user's machine                                                                                               |
| `.exe`, `.msi`                         | `windows-latest`                                                                                                        | the only Windows runner. It has developer tools, against FR-002; the existing "no VC++ runtime DLL" check in `desktop-release.yml` covers the one fault that tools would hide (missing runtime) |
| `.dmg` arm64, Homebrew                 | `macos-latest` (Apple Silicon)                                                                                          |                                                                                                                                                                                                 |
| `.dmg` x86_64, Homebrew Intel          | `macos-latest` under Rosetta 2                                                                                          | the same x86_64 file executes; the desktop build already avoids the Intel runners GitHub is retiring. The probe prints which one it used                                                        |
| `.apk` x86_64                          | Android emulator x86_64, API 35 (the e2e AVD and its snapshot cache)                                                    |                                                                                                                                                                                                 |
| `.apk` arm64                           | the same emulator                                                                                                       | Android 11+ x86_64 system images translate arm64 code; installing the arm64 APK there runs the arm64 file. Install, update and library loading only, see below                                  |

The arm64 APK cannot start fully on any x86_64 image: on Android 11, 12, 14 and 15 (run 50545837209 and local runs,
2026-12-22) the translator crashes with a null pointer in the constructor of `libonnxruntime.so`, most likely its CPU
detection, which reads an x86 `/proc/cpuinfo`; the Android 13 image does not translate arm64 at all. The linker runs
constructors only after it found every library, so the probe accepts exactly this crash and still fails on a missing
library or any other one. A full start of the arm64 APK stays a manual check on a phone.

What the first runs showed (up to v3.3.1): every file and method ran on the machines of this table. The hosted macOS
runners are the weak point: GitHub cancelled macOS jobs that no runner picked up, in release runs and in the run of
quickstart R2. "Re-run failed jobs" repeats only those, and the release stops until they passed.

## R6 Unsigned installers

Windows and macOS installers stay unsigned (spec Assumptions). A file downloaded by a browser and a cask installed by
Homebrew carry `com.apple.quarantine`; Gatekeeper then refuses to open the unsigned app until the person allows it in
System Settings. The macOS probe checks that the cask install set the attribute (so the test sees what users see),
then removes it, which is what "Open Anyway" does, and starts the program. The `.dmg` probe does the same after copying
the app. SmartScreen does not apply to `msiexec` and to a setup program started without the Zone.Identifier stream.

## R7 The release gate in order

1. `guard` (tag on main, version), `ci`, `desktop`, `android`: as today.
2. **Download tests** (new reusable workflow `install-tests.yml`, part `downloads`): every file on its machine (R5).
3. `publish`: creates the GitHub release with every file, `SHA256SUMS.txt` and `install-methods.json`, **as a
   prerelease**.
4. **Candidate tests** (`install-tests.yml`, part `candidate`): wait up to 20 min until each candidate repository
   serves the version (sync every 5 min), then every repository method with the page's commands rewritten to the
   candidate channel, including the update from the latest release; the Homebrew test with the cask rendered for the
   candidate.
5. `promote`: `gh release edit --prerelease=false --latest`; dispatch `sync-cask.yml`.
6. **Published check** (`install-tests.yml`, part `published`): wait up to 60 min (SC-004) until the stable repositories
   and the cask name the version, then run the repository and Homebrew methods with the page's commands unchanged.

A failure in 2 or 4 stops before anything is served (FR-012). A failure in 6 cannot be undone automatically (the
release is out); the run fails, names method, system and observation, and the operator releases a fix.
`gh release edit --prerelease` makes only the downloads and Homebrew fall back to the previous release: the APT and RPM
repositories keep every version they served (contracts/candidate-channel.md "Old versions") and offer the highest one.

A tag that was published once, also as a prerelease, is never filled again: the server does not fetch the same tag
twice, so its candidate channel would test the old files and pass new, untested ones on to stable. `publish` refuses it.

"Re-run failed jobs" repeats only the failed tests; builds and the release are not repeated (US4 scenario 3).

## R8 One description of the install commands

**Decision**: `packaging/install-methods.json` in haex-vault, checked against
[contracts/install-methods.schema.json](contracts/install-methods.schema.json). It holds, per method, the platform,
the systems it is tested on, the commands (setup, install, update) exactly as the page shows them, and how the
candidate channel differs. Then:

- the install tests build their matrix from it (`fromJSON`) and run its commands;
- the release attaches it as `install-methods.json`; the website reads the latest release's copy from GitHub, so the
  page always shows the commands that were tested for the release it offers (it first mirrored release assets; the
  mirror was removed, see tasks.md T035);
- `scripts/ci/check-install-methods.py` fails when a method has no system to test on, a command uses a placeholder the
  tests do not know, or the workflow's jobs do not cover every method (FR-016).

Texts (titles, descriptions) stay in the website's translations; only commands and file patterns are shared.

**Alternatives**: the website's TypeScript file as the source, read by CI from the other repository (a cross-repository
read of a moving branch, which the constitution forbids for anything consumed); a shared npm package (two release
trains for one JSON file).

## R9 Distributions and update path

Ubuntu 24.04 (oldest with glibc 2.39), Debian 13, Fedora 43, openSUSE Tumbleweed, Arch (rolling). The update test
installs the latest release from the stable repository with the page's commands, then adds the candidate channel and
runs the page's update command; for the published check it installs the previous version by pinning it
(`apt-get install haex-vault=<previous>`, `dnf install haex-vault-<previous>`, pacman from the cache URL), then runs the
update command. The repositories keep old versions (aptly `-force-replace` keeps other versions; `createrepo_c --update`
and `repo-add` are additive).

## R10 Version reading

The app version is read in three copies (`release.yml` `guard`, `desktop-release.yml` `version`,
`android-release.yml`). The new tests need it too, so it moves into `scripts/ci/app-version.sh` (prints the version,
fails when `tauri.conf.json` and `Cargo.toml` disagree, optionally checks a tag), called by all of them.
