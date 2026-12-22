# Quickstart: check every install method

Validation guide for spec 124. Commands run from the repository root unless stated.

## Prerequisites

- Docker (the Linux probes start distribution containers).
- The operator has deployed the repaired `haex-vault-package-repo` role (`haexhub/ansible`, `haex.space.play.yml`, tag
  `haex-vault-package-repo`) and set the secret `HOMEBREW_TAP_DISPATCH_TOKEN` in haex-vault.
- A release `v<version>` built by the release workflow, or its artifacts from a manual `Desktop release` run.

## L1 Linux downloads, locally

```bash
gh release download v<version> -R haex-space/haex-vault -p '*linux*' -D <empty dir>
for image in ubuntu:24.04 debian:13; do
  docker run --rm -v "$PWD/scripts/ci:/probe:ro" -v "<dir>:/pkg:ro" "$image" \
    bash /probe/linux-install-probe.sh /pkg/haexvault-<version>-linux-x86_64.deb
done
```

Same for the `.rpm` on `fedora:43` and `opensuse/tumbleweed`, the AppImage on `fedora:43` and `ubuntu:24.04`.
Expected: each ends with `OK: … installs and starts on <distribution>`. On v3.2.2 the deb and the rpm fail with
`misses: libsherpa-onnx-c-api.so` (the fault this spec was written for).

## L2 Linux repositories, as the page says

```bash
docker run --rm -v "$PWD/scripts/ci:/probe:ro" -v "$PWD/packaging:/methods:ro" fedora:43 \
  bash /probe/linux-install-probe.sh --method dnf --channel stable /methods/install-methods.json
```

Repeat for `apt` (`ubuntu:24.04`, `debian:13`), `zypper` (`opensuse/tumbleweed`), `pacman` (`archlinux:latest`).
Expected: version = the latest release, `OK`. Also by hand: `curl -fsS https://apt.haex.space/pubkey.gpg | gpg
--show-keys` prints the fingerprint the page shows.

## L3 The page and the tests agree

```bash
python3 scripts/ci/check-install-methods.py
```

Expected: passes. Remove one system from a method in `packaging/install-methods.json`, or add a method without
systems: it fails and names the method. On https://haex.space/de/install every snippet equals the method's
`commands.install` of the latest release's `install-methods.json`.

## R1 A release goes through the gate

Tag a release (README, "Releases"). Expected in the `Release` run, in order: download tests (Linux, Windows `.exe` and
`.msi` with uninstall, both `.dmg`, both APKs with update from the previous release) → the GitHub release appears as
**Pre-release** → candidate tests (APT, DNF, Zypper, Pacman on the candidate channel with update; Homebrew with the
candidate cask) → the release becomes **Latest** → the published check passes within 60 min. Afterwards
`brew info --cask haex-vault` and `apt-cache policy haex-vault` in a container name the new version.

## R2 A broken method stops the release

A release tag must be on main (`release.yml` `guard`), so the gate is shown on a throwaway pull request: remove
`libasound2t64 | libasound2` from `src-tauri/tauri.linux-x86_64.conf.json` (never merged). Expected: the PR's
`Desktop release` run fails in "Ubuntu 24.04, deb" naming `libasound.so.2`. `release.yml` calls the same jobs before
`publish`, so a release with this fault would have created no GitHub release, and the repositories and the cask would
have stayed on the previous version. Close the PR and delete the branch afterwards.

## M1 By hand on real machines

Once per release cycle, on a real Fedora workstation, an Ubuntu desktop, a Windows 11 PC, an Apple Silicon Mac and an
Android phone: follow https://haex.space/de/install from a clean user account and open HaexVault. Expected: running in
under 10 minutes (SC-002); Windows and macOS show the unsigned-file warning once.
