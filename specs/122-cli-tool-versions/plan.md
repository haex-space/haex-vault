# Implementation Plan: Newer CLI tool versions than the tested ones

**Branch**: `122-cli-tool-versions` | **Date**: 2026-12-23 | **Spec**: [spec.md](spec.md)

## Summary

The user may install a vendor version that haex-vault has not tested. The app asks the vendor when the user asks,
verifies the download with the vendor's signed data, shows what is not known, and treats the version's approvals as
unverified. Three stages (operator, 2026-12-23): 1 Claude Code, 2 the signed list of version facts, 3 Codex and Abacus AI.
Only stage 1 is planned in detail; stages 2 and 3 get their own plan update before their tasks.

## Technical Context

**Language/Version**: Rust 1.95 (Tauri), TypeScript with Vue/Nuxt
**Primary Dependencies**: existing `reqwest`, `semver`, `sha2`, `ed25519-dalek` (stage 2); new `pgp` 0.22 without default
features (rPGP, MIT/Apache)
**Storage**: files in the vault folder only (`cli-tools/<vendor>/`); nothing synced, no database migration
**Testing**: `cargo test`, `pnpm check:*`, one E2E scenario against the stand-in release host
**Target Platform**: desktop (Linux, macOS, Windows); mobile has no delegates
**Constraints**: no request at vault open or in the background; no identifiers in requests; nothing runs unverified

## Constitution Check

- Secrets: the signing key of stage 2 stays out of the repository and CI (FR-020). Pass.
- Paths in config: none added. Pass.
- Relay or host unavailability never blocks local work: the tested versions install and run offline (FR-006). Pass.
- UI feedback: failures are toasts, lasting states stand inline, no success messages. Pass.
- File size (500 lines): `installed.rs` (466) and `commands.rs` (378) do not grow; new logic gets new files. Pass.
- Re-check after design: no violation; no entry in Complexity Tracking.

## Reuse

Stage 1 (Claude only):

**Reused as it is**

- Download, checksum, unpack, start check and atomic publish: `cli_tools::install::install` takes any artifact
  (`src-tauri/src/cli_tools/install.rs:182`, `InstallContext` `:141`)
- Cancel, progress and changed events: `src-tauri/src/cli_tools/commands.rs`
- Unconfirmed state, go back and pruning: `cli_tools/uses.rs`, `cli_tools/installed.rs`
- Containment and the Claude web block with its tool allow-list: `adapters/cli_delegate/web_block.rs:20`
- Stand-in release host for tests: `cli_tools/stand_in.rs`

**Extended**

- `VendorDefinition` (`cli_tools/catalog.rs:39`): optional `updates` (minimum, blocked, latest address, address template,
  release key)
- `plan_for_host` (`commands.rs:114`): also plans a vendor-verified version that is not in the list
- `installed::scan`/`inspect` (`installed.rs`): honours the selected version; fixes the AVX2 assumption for unlisted
  versions
- `status::derive` (`status.rs:125`): rating, newest known version, time of the check
- `unverified_vendors` (`providers/connect.rs:370`): decides by the version in use
- Claude launch (`adapters/cli_delegate/claude.rs:96`): refuses an unverified version when the posture asks
- `isHeldBack` (`useModelInventory.ts:93`): holds models back only under an asking posture; today it does so in every
  posture
- `approvalsUnverified` in `rowState.ts`, `useDelegateVendor.ts` and `StatusSection.vue`; `add-version.ts` writes minimum
  and blocked

**New**

- `cli_tools/vendor_release.rs`: asks the newest version, fetches manifest and signature, verifies, keeps the answer for
  one hour
- `cli_tools/rating.rs`: tested, untested, below minimum, blocked (`status.rs` has only two booleans)
- The dependency `pgp` (rPGP, MIT/Apache) for the signature check, plus the release key as a file; nothing in the
  repository verifies OpenPGP

**Changes to this list from research** (see [research.md](research.md)):

- `isHeldBack` stays as it is; the Rust command behind it takes the active profile's posture into account (R5).
- The release key is a field of the catalog, not a separate file, so a test catalog can bring its own key (R2).
- `uses::prune` is also extended: it prunes relative to the selected version (R6).
- `models::download` gains a variant that refuses redirects to other hosts (R4).

## UI Building Blocks

**Reused as it is**

- `SettingsRow` (`src/components/settings/Row.vue`): installed version with its rating, newest version and time of the
  check, standing reasons
- `UiButtonIcon`: "Check for updates", update and go back in the status row
- `SettingsProviderRow` (`src/components/settings/ProviderRow.vue`): the update mark already exists
- `SettingsGroup` and the disabled model entry in the picker

**Extended**

- `ShadcnAlertDialog`: also confirms installing an untested version; `DESIGN.md` gains this use, since it now names
  destructive actions only
- `rowState.ts` with `SettingsProviderStateLine`: states "update available, not tested", "blocked", "below minimum"
- The "approvals unverified" row in `StatusSection.vue`: gains the action "Use the newest tested version"

**New**

- `src/components/settings/provider/UntestedVersionDialog.vue`: the content of the notice (FR-008) with up to two choices.
  It is composed from the alert dialog and lives in its own file because `StatusSection.vue` is already large.

## Project Structure

```text
specs/122-cli-tool-versions/   spec.md plan.md research.md data-model.md quickstart.md contracts/
src-tauri/src/cli_tools/       catalog.json catalog.rs status.rs installed.rs uses.rs
                               vendor_release.rs rating.rs selection.rs commands_updates.rs   (new)
src-tauri/src/adapters/cli_delegate/claude.rs, src-tauri/src/providers/connect.rs
src/components/settings/provider/{StatusSection,VendorView,UntestedVersionDialog}.vue
src/lib/{cli-tools.ts,providers/rowState.ts}, src/i18n/locales/{de,en}.json
scripts/cli-tools/add-version.ts, scripts/e2e/scenarios/, DESIGN.md
```

## Stages

**Stage 1, Claude Code** (US1, US2, US4, US3 with the shipped minimum and blocked list). Order: catalog fields and
rating; vendor check and verification; planning an unlisted install and the selected version; approvals gate (picker and
launch); status and UI; E2E.

**Stage 2, signed list** (US5, US6). One JSON envelope `{ "payload": "<JSON text>", "signature": "<base64 Ed25519>" }`;
the signature covers the exact bytes of `payload`, so no canonical form is needed. `deny_unknown_fields` rejects forbidden
fields. Two pinned keys, a sequence stored in the vault folder, checked again at load. **Before its tasks**: the operator
confirms where the list is published and who holds the key (spec Q3). A GitHub release asset redirects to another GitHub
host, which the fetch must allow for this one address.

**Stage 3, Codex and Abacus AI**. Codex: the release's checksum file and GitHub's asset digest. Abacus AI: a Sigstore
verifier in the app is not researched; if it cannot be added, its untested versions stay unavailable (FR-005).
