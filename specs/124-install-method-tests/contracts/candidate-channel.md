# Contract: the repositories' stable and candidate channels

Served by the `haex-vault-package-repo` role in `haexhub/ansible` (research R1, R2). Every file is signed with the key
whose fingerprint the install page shows (`92B1 6ADF 139D F0D5 BA0B 2C8A 7940 193A 39D0 D4EA`), published as
`pubkey.gpg` on each of the three hosts.

## Which release each channel serves

| Channel   | Source                                                                   | State file            |
| --------- | ------------------------------------------------------------------------ | --------------------- |
| stable    | `GET /repos/haex-space/haex-vault/releases/latest` (never a prerelease)  | `.last-tag`           |
| candidate | the newest release with `prerelease: true` whose version is above stable | `.last-candidate-tag` |

A channel changes only when its source names another tag, and only after every one of its repositories was built and
signed (the state file is written last). A failed build leaves the channel on its previous release. When there is no
newer prerelease, the candidate channel keeps its last release; nothing reads it then.

## Addresses

| Method      | stable                                                            | candidate                                                            |
| ----------- | ----------------------------------------------------------------- | -------------------------------------------------------------------- |
| APT         | `deb [arch=amd64 signed-by=…] https://apt.haex.space stable main` | `deb [arch=amd64 signed-by=…] https://apt.haex.space candidate main` |
| DNF, Zypper | `baseurl=https://rpm.haex.space/`                                 | `baseurl=https://rpm.haex.space/candidate/`                          |
| Pacman      | `Server = https://arch.haex.space/$arch`                          | `Server = https://arch.haex.space/candidate/$arch`                   |

Architectures: `amd64` / `x86_64` only (FR-010). The package is `haex-vault` everywhere.

## How the tests see that a channel serves a version

- APT: `dists/<channel>/main/binary-amd64/Packages` has `Package: haex-vault` with `Version: <version>`.
- RPM: `repodata/repomd.xml` → primary metadata lists `haex-vault` `<version>`.
- Pacman: `x86_64/haex-vault.db` lists `haex-vault-<version>-1`.

- Homebrew (stable only): `Casks/haex-vault.rb` on the tap's `main` names the version.

`scripts/ci/install_channel.py wait <method> <channel> <version> <minutes>` polls these every 30 s: up to 20 min for the candidate, up to 60 min for stable after promotion
(SC-004). Timing out fails the run and prints what each address served.

## Old versions

Both channels keep earlier versions (aptly keeps other versions, `createrepo_c --update` and `repo-add` are additive),
so the update tests can install the previous version by pinning it.
