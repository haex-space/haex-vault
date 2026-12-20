# Implementation Plan: Every install method tested, every release

**Branch**: `docs/124-install-method-tests` | **Date**: 2026-12-19 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/124-install-method-tests/spec.md`

## Summary

Every way the install page offers gets a test that installs HaexVault the way the page says and starts it, and the
release becomes visible to users only after those tests passed. Most of the machinery already exists and is broken
rather than missing: the Linux repositories are built by a server container from `haexhub/ansible` that is not
deployed and no longer matches the release's file names, and the Homebrew cask is written by a tap workflow that
GitHub switched off and that still expects the legacy app. Both are repaired and kept pull-based, with the signing key
staying on the server (operator, 2026-12-19).

The release gate works through GitHub's own "prerelease" state: the release run publishes a prerelease, which no
install method serves; the server builds a separate candidate channel from it; the repository and Homebrew tests run
against that channel; only then is the release promoted to latest, which every method follows. One file,
`packaging/install-methods.json`, holds the commands; the tests run it and the website shows it. Decisions:
[research.md](research.md) R1-R10.

## Technical Context

**Language/Version**: Bash and PowerShell (probes), GitHub Actions YAML, Python 3 (the check, like the other
`scripts/ci/*.py`), Jinja2 templates in the Ansible role, TypeScript/Vue in the website (`haex-space`), Ruby (the cask).

**Primary Dependencies**: Docker on the Ubuntu runner; distribution images `ubuntu:24.04`, `debian:13`, `fedora:43`,
`opensuse/tumbleweed`, `archlinux:latest`; Homebrew on `macos-latest`; `ReactiveCircus/android-emulator-runner` (already
pinned in `ci.yml`); aptly, createrepo_c, repo-add, gpg in the role's container (unchanged). **No new dependency in the
app.**

**Storage**: none. The repositories live in the role's `repo-data` volume as today.

**Testing**: the probes are the tests; each prints what it saw (contracts/install-probes.md). `check-install-methods.py`
gets a unit test beside the other `scripts/ci/test_*.py`. The role's sync gets a container test in the ansible
repository (build the image, run one sync against a fixed release, check the three channels).

**Target Platform**: release runners (Ubuntu 24.04, Windows, macOS on Apple Silicon), the `haex.space` server (Ubuntu
26.04, Docker, Traefik).

**Project Type**: CI and release infrastructure across four repositories: haex-vault, `haexhub/ansible`,
`haex-space/homebrew-vault`, `haex-space/haex-space`.

**Performance Goals**: download tests in parallel, each under 15 min; candidate channel serves a new prerelease within
10 min (sync every 5 min); stable channels and cask within 60 min after promotion (SC-004).

**Constraints**: workflow files stay under the 500-line limit (`desktop-release.yml` is 355 lines after #1462), so the
tests go into a reusable `install-tests.yml`; no signing key or upload access in GitHub; probes need no display.

**Scale/Scope**: 12 methods, 20 method/system pairs, 3 test parts per release. About 8 new files and 6 changed in
haex-vault, 4 changed in ansible, 3 in the tap, 3 in the website.

## Constitution Check

Gate, from `.specify/memory/constitution.md` v1.4.0 and `.spaex/constitution.md`:

| Principle                                     | Status                                                                                                                                                                                                                                                                                                |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I No secrets in git                           | Pass. The repository key stays in the ansible repository's encrypted secrets and on the server; the one new GitHub secret (`HOMEBREW_TAP_DISPATCH_TOKEN`) is a repository secret, not a file.                                                                                                         |
| II No local absolute paths                    | Pass. All paths repository-relative.                                                                                                                                                                                                                                                                  |
| III Project identity                          | Not touched.                                                                                                                                                                                                                                                                                          |
| IV, V Pinned revisions, opt-in sources        | Pass with one deliberate exception: the candidate and published tests read the live tap (`homebrew-vault` `main`) and the live repositories, because what users receive is exactly what they must test. Nothing is built from them. The role is referenced by commit (`haexhub/ansible` `b1fa98690`). |
| VI Self-modifying instructions review-gated   | Pass. Every change is a PR in its repository.                                                                                                                                                                                                                                                         |
| VII Relay unavailability                      | Not touched.                                                                                                                                                                                                                                                                                          |
| VIII No concealment                           | Pass. Failures name method, system and observation.                                                                                                                                                                                                                                                   |
| Conventional commits; PR to `main`; no squash | Pass; delivery is a stack of PRs per repository below.                                                                                                                                                                                                                                                |
| Phasing discipline                            | Pass. Builds on #1462 (merged first).                                                                                                                                                                                                                                                                 |
| `haex-vault-ui-feedback` rule                 | Not touched (no app UI).                                                                                                                                                                                                                                                                              |
| One implementation per rule                   | Pass. Commands in one file (R8); cask written by one script (R3); version read by one script (R10); start check defined once (R4).                                                                                                                                                                    |
| Every device and OS                           | Pass; this spec is that rule applied to installation. iOS stays out per the standing decision.                                                                                                                                                                                                        |
| Tests carry diagnostics                       | Pass (contracts/install-probes.md).                                                                                                                                                                                                                                                                   |
| File size limit                               | Pass by placing the tests in `install-tests.yml` and one probe per platform.                                                                                                                                                                                                                          |

Post-design re-check (after Phase 1): unchanged; no violation to justify.

## Reuse

Matched against haex-vault `main` at `c0a78abaf` plus PR #1462, `haexhub/ansible` at `b1fa98690`,
`haex-space/homebrew-vault` `main`, `haex-space/haex-space` at `0124023`.

### Reused as it is

| Piece                                                                              | Location                                                                                     |
| ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Linux container probe and the start check `--mcp-agent` without slug               | `scripts/ci/linux-install-probe.sh` (#1462), `src-tauri/src/mcp_server/helper.rs:82`         |
| Emulator setup (KVM, AVD snapshot cache, `android-emulator-runner`, x86_64 API 35) | `.github/workflows/ci.yml` job "Android end-to-end"                                          |
| APK signature check                                                                | `.github/workflows/android-release.yml` "Check the signatures"                               |
| "No VC++ runtime DLL" check                                                        | `.github/workflows/desktop-release.yml`                                                      |
| Repository signing key `92B16ADF…D4EA`                                             | `haexhub/ansible` `secrets/haex.space.yml`                                                   |
| Release asset mirror of the website                                                | `haex-space` `server/utils/release-storage.ts`, `server/api/webhooks/github-release.post.ts` |

### Extended

| Piece                              | Location                                                                                                         | Gains                                                                                                       | Callers touched                                          |
| ---------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| Job `linux-install`                | `.github/workflows/desktop-release.yml`                                                                          | moves into `install-tests.yml` part `downloads`, matrix from `install-methods.json`                         | `release.yml`, PR trigger of `desktop-release.yml`       |
| `linux-install-probe.sh`           | `scripts/ci/`                                                                                                    | method mode (`--method`, `--channel`, `--update-from`), Arch container                                      | new candidate and published tests                        |
| `publish`                          | `.github/workflows/release.yml`                                                                                  | publishes as prerelease, attaches `install-methods.json` (12 files), then `promote` and the published check | the release process (README "Releases")                  |
| Package repository role            | `haexhub/ansible` `roles/haex-vault-package-repo/` (`templates/sync.sh.j2`, `defaults/main.yml`, Traefik labels) | new file names, ALSA in `DEB_TO_ARCH_DEP`, x86_64 only, candidate channel                                   | `haex.space.play.yml`, `arch-package-repo-only.play.yml` |
| Cask and its sync                  | `homebrew-vault` `Casks/haex-vault.rb`, `.github/workflows/sync-cask.yml`                                        | new names, rewrite in `scripts/render-cask.sh`, `workflow_dispatch` from the release                        | release run's candidate test                             |
| Install page                       | `haex-space` `app/composables/useInstallMethods.ts`, `app/pages/install/index.vue`, `server/api/releases/`       | commands from the latest release's `install-methods.json`; `arm64` gone                                     | the page only                                            |
| App version reading (three copies) | `release.yml` `guard`, `desktop-release.yml` `version`, `android-release.yml`                                    | one `scripts/ci/app-version.sh`                                                                             | all three workflows                                      |

### New

| Piece                       | What it is                                                                 | Looked at, and why it cannot be extended                                                                                                             | File                                                                    |
| --------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| Install methods description | Commands, files, systems per method (schema in contracts)                  | Only the website's TypeScript snippets exist; a workflow cannot read them, and reading another repository's branch is forbidden for consumed content | `packaging/install-methods.json`                                        |
| Methods check               | Coverage and consistency (data-model rules)                                | `check-docs.py` checks spec files and links only                                                                                                     | `scripts/ci/check-install-methods.py` + `test_check_install_methods.py` |
| Windows probe               | Silent install, start, uninstall                                           | `run-platform-probe.ts` needs a `platform-probe` build, not the release file                                                                         | `scripts/ci/windows-install-probe.ps1`                                  |
| macOS probe                 | dmg and cask install, quarantine, Rosetta                                  | same                                                                                                                                                 | `scripts/ci/macos-install-probe.sh`                                     |
| Android probe               | Release APK install, update, start                                         | `android-platform-probe.sh` uses `run-as`, which a release APK refuses                                                                               | `scripts/ci/android-install-probe.sh`                                   |
| Install tests workflow      | Parts `downloads`, `candidate`, `published`                                | `desktop-release.yml` would pass 500 lines                                                                                                           | `.github/workflows/install-tests.yml`                                   |
| Channel wait                | Polls a channel until it serves a version (contracts/candidate-channel.md) | none                                                                                                                                                 | `scripts/ci/wait-for-channel.sh`                                        |

### Placement and size

`desktop-release.yml` keeps building; `install-tests.yml` holds every test; each probe is one file per platform. The
role's `sync.sh.j2` (about 420 lines) gets the channel loop by turning today's body into a function called once per
channel, not by copying it.

## UI Building Blocks

```text
design: this feature has no user-facing UI, nothing to check.
```

The install page in `haex-space` keeps its components; only the source of the commands changes.

## Project Structure

### Documentation (this feature)

```text
specs/124-install-method-tests/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── install-methods.schema.json
│   ├── candidate-channel.md
│   └── install-probes.md
├── checklists/requirements.md
└── tasks.md            # /speckit-tasks
```

### Source Code

```text
haex-vault
├── packaging/install-methods.json
├── scripts/ci/
│   ├── app-version.sh
│   ├── check-install-methods.py
│   ├── test_check_install_methods.py
│   ├── linux-install-probe.sh          (extended)
│   ├── windows-install-probe.ps1
│   ├── macos-install-probe.sh
│   ├── android-install-probe.sh
│   └── wait-for-channel.sh
└── .github/workflows/
    ├── install-tests.yml               (new, reusable)
    ├── desktop-release.yml             (build only; PR trigger calls install-tests downloads)
    ├── android-release.yml             (version script)
    ├── release.yml                     (prerelease → candidate tests → promote → published check)
    └── ci.yml                          (runs check-install-methods.py)

haexhub/ansible   roles/haex-vault-package-repo/{defaults/main.yml, templates/sync.sh.j2, templates/docker-compose.yml.j2, tests/}
homebrew-vault    Casks/haex-vault.rb, scripts/render-cask.sh, .github/workflows/sync-cask.yml
haex-space        server/api/releases/install-methods.get.ts, app/composables/useInstallMethods.ts, app/pages/install/index.vue
```

**Structure Decision**: tests and the methods file live in haex-vault, beside the release they guard; serving stays
where it is (server role, tap, website).

## Delivery

Each PR is independently mergeable; order matters only where noted.

| PR  | Repository     | Content                                                                                                                                                        | Needs                                                                         |
| --- | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| 0   | haex-vault     | #1462: rpath, ALSA, Linux download tests, 3.2.3                                                                                                                | merged and tagged first                                                       |
| A   | haex-vault     | `install-methods.json`, schema, check + its test, `app-version.sh`, `install-tests.yml` part `downloads` (Linux from the JSON), `desktop-release.yml` calls it | 0                                                                             |
| B   | haex-vault     | Windows and macOS (dmg) probes in part `downloads`                                                                                                             | A                                                                             |
| C   | haex-vault     | Android probe (both APKs, update from the latest release's APK) in part `downloads`; `release.yml` runs part `downloads` before `publish`                      | A                                                                             |
| D   | ansible        | role: names, ALSA, x86_64, candidate channel, container test                                                                                                   | operator deploys with `haex.space.play.yml`; `pubkey.gpg` and `stable` answer |
| E   | homebrew-vault | cask names, `render-cask.sh`, dispatch                                                                                                                         | none                                                                          |
| F   | haex-vault     | parts `candidate` and `published`, prerelease → promote in `release.yml`, `wait-for-channel.sh`, secret check                                                  | B, C, D deployed, E merged, secret set                                        |
| G   | haex-space     | page reads `install-methods.json`; `arm64` removed                                                                                                             | A released once (the asset exists)                                            |
| H   | haex-vault     | quickstart run on a real release, tasks ticked, README "Releases"                                                                                              | F, G                                                                          |

## Deferred

- Linux arm64 builds (the repositories and the page then gain `arm64`; its own spec).
- Signing the Windows and macOS installers (needs certificates; Homebrew and Gatekeeper warnings stay until then).
- Nightly builds and their channel.
- Cleaning old versions out of the repositories (they are kept on purpose for the update tests).

## Complexity Tracking

No constitution violation to justify.
