# Research: 122

## R1: Claude Code's release data (measured 2026-12-23)

- `https://downloads.claude.ai/claude-code-releases/latest` answers 200 with the bare version (`2.1.357`), no redirect.
- `<base>/<version>/manifest.json` carries `version`, `platforms.<key>.{binary,checksum,size}`; `manifest.json.sig` is an
  armored detached signature. Keys include `linux-x64`, `linux-arm64`, `darwin-*`, `win32-*`, and `*-musl` (not used).
- It also carries `manifestSignatureEnforcement`, `rollbackIndex`, `sdkCompat`; not used.
- **Decision**: check = `latest` only; manifest and signature at install time. **Alternative**: all three at check time,
  rejected: three requests for a view that is often only looked at, against US4.

## R2: Verifying the signature

- **Measured**: `pgp` 0.22 (`default-features = false`) reads Anthropic's published key
  (`31ddde24ddfab679f42d7bd2baa929ff1a7ecace`), verifies the 2.1.355 manifest with the primary key and rejects a tampered
  manifest. The key has no subkeys. Built with rustc 1.98; the project's minimum is 1.95, the crate's 1.89.
- **Decision**: the armored key is a catalog field. The app parses it and checks the pinned fingerprint.
- **Alternatives**: `sequoia-openpgp` (LGPL, C crypto backend); calling `gpg` (a host program, against 094).

**Version** (found in implementation): 0.23 needs `rsa` 0.10, which cannot sit beside the `=0.10.0-rc.18` that `russh`
and `ssh-key` hold. 0.22 uses `rsa` 0.9, a different major. OSV lists no open advisory for 0.22 (all fixed by 0.19).

## R3: Which version is offered

One `latest` pointer exists, so "newest installable" is that version unless it is below the minimum or blocked; then the
view says why and offers the newest tested one. First install from "not installed" stays the newest tested version.
A failed start check publishes nothing, so FR-016's recovery is the ordinary "Install" of the tested version: no extra code.

## R4: Redirects and the client name

`models::download::download_to_file` follows redirects and sends `haex/<version>`; model downloads need both. **Decision**:
the vendor check and a vendor-verified download use a client that follows redirects only to hosts of the vendor definition
and sends `haex`.

## R5: Where the approvals are enforced

- The posture of a delegate run is a right of the model's agent profile (`AutonomyMode`, spec 083), not the chat's
  manual/auto/plan switch.
- **Decision**: the launch refuses (`mode != Ungated && !approvals_verified`), as Abacus does in `spawn.rs:57`.
  `cli_delegate_unverified_approvals` names a vendor only when its version in use is unverified **and** the active profile
  asks, so the picker's code does not change. The provider view shows the reason whenever the version is unverified.
- Existing difference found: the picker holds Abacus back even under an ungated profile. This change removes it.

## R6: The selected version

`resolve` takes the highest complete version. "Use the newest tested version" needs a lower one. **Decision**: a file
`cli-tools/<vendor>/selected` with the version; without it, or when that folder is not usable, the old rule applies.
Pruning is relative to the selected version. **Alternative**: delete the higher version folders instead; less code, but
FR-004 and FR-016 ask for a selection and "Go back" would be lost.

## R7: Unlisted versions on an old CPU

`inspect` treats an unlisted `linux-x64` install as needing AVX2 (`is_none_or`), so on a baseline host it would read as
"for another device". **Decision**: for an unlisted version the answer comes from the vendor's listed versions.

## R8: Protocol and tools of an untested version

The web block stays in force: `--tools` is an allow-list, so a new built-in tool is off, and `confirm_claude_init` refuses
a start that lists a web tool. Sign-in and a model turn with an untested version cannot be checked without an account.

## R9: Codex's release data (measured 2026-12-28)

- `https://api.github.com/repos/openai/codex/releases/latest` answers without a sign-in (60 requests an hour per address),
  about 345 KB: `tag_name` (`rust-v0.180.0`), and per asset `name`, `size` and `digest` (`sha256:…`).
- Each release holds `codex-package_SHA256SUMS`. Sigstore bundles exist for the Linux assets only.
- A download from `github.com` redirects to `release-assets.githubusercontent.com`.
- The package of 0.180.0 still says `"layoutVersion": 1` in `codex-package.json`.
- **Decision**: check = the latest-release request. Install = the release by tag and the checksum file; the asset's digest
  and the listed sum must agree, and size comes from the release. **Alternative**: the Sigstore bundle, rejected: not
  published for every platform.

## R10: Abacus AI's release data (measured 2026-12-28)

- `https://apps.abacus.ai/api/v0/_getCodellmCliVersion?channel=latest` answers `{"result":{"version":"2.10.29"}}`; the
  vendor's install script asks the same address. `static.abacus.ai` publishes no listing, checksum file or manifest.
- Each archive holds the program and a Sigstore bundle (v0.3, message signature, Fulcio certificate, Rekor entry).
- **Decision**: the archive is downloaded over TLS from the listed host, unpacked into staging, and the program is checked
  against its bundle and the release identity (096) before anything of it runs. Size and hash of the archive are not
  known in advance.

## R11: Verifying a Sigstore bundle in the app (measured 2026-12-28)

- `sigstore-verify` 0.18 with a trusted root read from a file verified the real 2.10.29 program (certificate chain, SCT,
  transparency log), refused it for the identity of 2.10.28 and refused a copy with one changed byte. It makes no request.
  About 14 new crates.
- **Decision**: use it; Sigstore's `trusted_root.json` ships with the app beside the catalog and is renewed with a release.
  A root that no longer fits makes the install fail, never pass.
- **Alternatives**: `sigstore` (sigstore-rs, much larger, fetches the root at run time); leave Abacus AI without newer
  versions.

## R12: What an unlisted package does not say

A listed archive carries its unpacked size; an unlisted one does not. **Decision**: the unpack limit and the free-space
check use twice the unpacked size of the newest listed version of that platform.

## R13: Codex's layout (FR-017)

No check of `codex-package.json` exists. **Decision**: the catalog names the file, field and value a package must have;
an install whose package says otherwise is refused before the start check.
