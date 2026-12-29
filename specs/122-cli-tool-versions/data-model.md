# Data model: 122 stage 1

## Vendor definition (`catalog.json`, new optional object `updates`)

| Field          | Meaning                                                 | Rule                                                      |
| -------------- | ------------------------------------------------------- | --------------------------------------------------------- |
| `minimum`      | Oldest version the adapter works with                   | semver; not above the newest tested                       |
| `blocked`      | `[{ from, to, reason }]`, inclusive range               | semver; `from <= to`; a tested version may not be blocked |
| `latest_url`   | Where the newest version is asked                       | https, host in `download_hosts`                           |
| `download_url` | Template with `{version}`, `{platform}`, `{executable}` | as above                                                  |
| `verifier`     | Object with `kind`, see below                           | one of the three kinds                                    |

| `verifier.kind`    | Fields                                                                                                                                  |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------- |
| `openpgp_manifest` | `manifest_url` (signature at the same address plus `.sig`), `release_key`, `release_key_fingerprint`                                    |
| `github_release`   | `release_url`, `checksums_url` (both with `{version}`), `tag_prefix`, `assets` (platform key to asset name)                             |
| `sigstore_bundle`  | `identity` (with `{version}`), `issuer`, `assets` (platform key to asset name), `bundle` (archive file path template with `{platform}`) |

A package vendor may also name `layout`: `{ file, field, value }` that an unpacked package must hold (FR-017).

A vendor without `updates` behaves as today.

## Version rating

`tested` (in the list, with the same hash as installed), `untested`, `below_minimum`, `blocked { reason }`.
Order of judgement: blocked, below minimum, tested, untested. Approvals are verified only for `tested`.
`below_minimum` and `blocked` are not started.

## Vault files (not synced)

| File under `cli-tools/<vendor>/` | Content                                                                                                                                  |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `latest.json`                    | `{ "version": "2.1.357", "checkedAt": <seconds since 1970> }`; reused for one hour                                                       |
| `selected`                       | the version chosen by the user; written after an install or choice while a higher version is installed, removed otherwise and on go back |
| `<version>/install.json`         | unchanged; its artifact hash is what the rating compares                                                                                 |

## Status (additions to `CliToolStatus`)

`rating`, `newestKnownVersion`, `newestKnownRating`, `checkedAt`, `blockedReason`, `newestBlockedReason`, `checksUpdates`.
`untested` and `outdated` are removed in favour of `rating`. "Not measured" (FR-009) and the unverified approvals of the
version (FR-010) follow from `rating` being `untested`, so they are no fields of their own.

## Transitions

check → `latest.json` written | toast, nothing changed
install untested (confirmed) → manifest verified → download → checksum → start check → published and `selected`,
unconfirmed → run ends normally → confirmed, older versions pruned
any failure before publish → previous version and `selected` unchanged
