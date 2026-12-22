# Data model: Every install method tested, every release

No database and no app data change. The entities are files and states of the release run.

## Install method (`packaging/install-methods.json`)

Schema: [contracts/install-methods.schema.json](contracts/install-methods.schema.json). One entry per way the page
offers:

| id              | platform | kind       | tested on                                                                       |
| --------------- | -------- | ---------- | ------------------------------------------------------------------------------- |
| `apt`           | linux    | repository | Ubuntu 24.04, Debian 13                                                         |
| `dnf`           | linux    | repository | Fedora 43                                                                       |
| `zypper`        | linux    | repository | openSUSE Tumbleweed                                                             |
| `pacman`        | linux    | repository | Arch                                                                            |
| `deb`           | linux    | download   | Ubuntu 24.04, Debian 13                                                         |
| `rpm`           | linux    | download   | Fedora 43, openSUSE Tumbleweed                                                  |
| `appimage`      | linux    | download   | Fedora 43, Ubuntu 24.04                                                         |
| `homebrew`      | macos    | homebrew   | macOS (Apple Silicon), macOS (Intel file under Rosetta)                         |
| `dmg`           | macos    | download   | `-macos-aarch64.dmg` on Apple Silicon, `-macos-x86_64.dmg` under Rosetta        |
| `windows-setup` | windows  | download   | Windows (`-windows-x86_64.exe`)                                                 |
| `windows-msi`   | windows  | download   | Windows (`-windows-x86_64.msi`)                                                 |
| `apk`           | android  | download   | emulator x86_64 (`-x86_64.apk`), same emulator translating arm64 (`-arm64.apk`) |

Rules (checked by `scripts/ci/check-install-methods.py`):

- `id` unique; every `download` file pattern matches a file name the release produces (the list `release.yml` counts).
- Every `candidate.from` occurs in `commands.install`; the replaced text names only the candidate addresses of
  [contracts/candidate-channel.md](contracts/candidate-channel.md).
- Commands name only `amd64` / `x86_64` (FR-010).
- Every method and system appears as a job in `install-tests.yml` (built from this file), and no job runs a method that
  is not here (FR-016).

## Install test (a job of `install-tests.yml`)

| Field    | Meaning                                                     |
| -------- | ----------------------------------------------------------- |
| part     | `downloads`, `candidate` or `published` (research R7)       |
| method   | `id` above                                                  |
| system   | one entry of the method's `systems`                         |
| file     | download methods: the file under test                       |
| result   | passed, failed, cancelled; cancelled never counts as passed |
| observed | the probe's diagnostics (contracts/install-probes.md)       |

## Release candidate (states of one release run)

```
built ──download tests pass──▶ prerelease ──candidate tests pass──▶ promoted ──published check passes──▶ released
  │                               │                                   │
  └─ fails: nothing published     └─ fails: stays a prerelease;      └─ fails: run red, operator decides
                                     every method keeps the old         (fix release, or back to prerelease)
                                     release
```

- `prerelease`: GitHub release exists with every file, `SHA256SUMS.txt`, `install-methods.json`; `prerelease: true`.
  The candidate channel builds from it; no install method on the page serves it.
- `promoted`: `prerelease: false`, marked latest; `sync-cask.yml` dispatched.
- `released`: the stable channel and the cask name the version and the page's commands pass unchanged.

## Repository key

`92B16ADF139DF0D5BA0B2C8A7940193A39D0D4EA`, kept in `haexhub/ansible` `secrets/haex.space.yml`, never in GitHub. Its
public part is served as `pubkey.gpg` on each repository host; the page shows the fingerprint (FR-008), and the
Pacman test checks the key it imported has exactly that fingerprint.
