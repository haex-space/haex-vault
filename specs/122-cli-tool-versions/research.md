# Research: 122 stage 1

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
