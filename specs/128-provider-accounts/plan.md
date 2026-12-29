# Implementation Plan: Several accounts per provider

**Branch**: `docs/128-provider-accounts-plan` (this plan); the build uses one branch per stage | **Date**: 2026-12-27 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/128-provider-accounts/spec.md`

## Summary

An account of a subscription vendor already is a `providers` row, and models, favorites, grants and profiles already name
that row. What is missing is that signing in, signing out, removing, the Abacus credential and the settings pick the row **by
vendor**. This plan makes each of them name the row. No table or column is added.

- **A sign-in has a target** (R1): a new account, or a given one. The target is held by the running sign-in, not sent again
  with the code.
- **The Abacus credential names its account** (R2). The first account keeps today's storage format; an entry without an
  account is used only by the row that is allowed to.
- **Sign out and remove work on one provider id; the program has an action of its own** (R3).
- **A run is counted for its account** (R4), so a running request of one account does not block the other.
- **The number of an unnamed account is part of the stored name** (R5).
- **The route takes a provider id for an account and a vendor key for "a new one"** (R6).

Reasons and rejected alternatives: [research.md](./research.md).

## Technical Context

**Language/Version**: Rust (Tauri 2), TypeScript (strict), Vue 3 / Nuxt 4 SPA. No new package.

**Storage**: the existing tables `providers` and the password manager's items; no migration ([data-model.md](./data-model.md)).

**Testing**: Rust tests beside their modules (`*_tests.rs`), stub programs as in the present delegate tests; Node checks
`check-provider-rows.ts` and `check-provider-search.ts`; e2e with the Abacus stand-in of `abacus-connect`.

**Target Platform**: Linux, macOS, Windows. Phones run no vendor program (094 FR-016) and only show what syncs.

**Constraints**: no secret in a log, error or event; errors as toasts; texts in `de.json` and `en.json`; files under 500 lines
(`connect.rs` has 456, `mod.rs` 448: new code goes into new or smaller files).

## Constitution Check

| Rule                           | Status                                                                                                   |
| ------------------------------ | -------------------------------------------------------------------------------------------------------- |
| graphify-first authoring       | Pass. The search for an existing lookup and naming helper started with `graphify query`; greps followed. |
| ui-feedback                    | Pass. A changed state is its own confirmation; errors are toasts; sign out and both removals ask first.  |
| ui-design                      | Pass. No new building block; the changed Provider view is written into `DESIGN.md` in stage B.           |
| ponytail (smallest change)     | Pass. No migration, no account table, no second store of the credential.                                 |
| no secrets, no local paths     | Pass. Errors and events carry the provider id, never the e-mail address or a credential.                 |
| PR for `main`, no squash merge | One pull request per stage.                                                                              |

## Reuse

**As it is**: `storage::get_provider`, `insert_provider`, `update_provider`, `clear_credentials`; `Provider::shown_name` and
`ProviderPayload` (`name` is already the name to show); `delete_cleanup::remove_provider`; `vendor_lock::hold`;
`StatusSection`, `ModelsSection`, `DisplayNameRow`, both sign-in dialogs; `providerIcon`.

**Extended**

| What                                                         | Where                                                     | Gains                                                        |
| ------------------------------------------------------------ | --------------------------------------------------------- | ------------------------------------------------------------ |
| `write_delegate_provider`                                    | `src-tauri/src/providers/connect/provider_row.rs`         | a target instead of the lookup by vendor                     |
| `DelegateConnectState`                                       | `src-tauri/src/providers/connect.rs`                      | one running sign-in per vendor, its target, a cancel for all |
| `delegate_credential`                                        | `src-tauri/src/providers/delegate_credential.rs`          | the custom field `account`                                   |
| `read_credential`                                            | `src-tauri/src/adapters/cli_delegate/abacus/run_files.rs` | the provider id the adapter already holds                    |
| `sign_out_in`, `delete_provider_in`                          | `src-tauri/src/providers/sign_out.rs`, `mod.rs`           | one provider id                                              |
| `Lease`                                                      | `src-tauri/src/cli_tools/uses.rs`, `runtime.rs`           | the account a run works for                                  |
| `providerListEntries`, `addChoices`, `providerSearchEntries` | `src/lib/providers/`                                      | accounts instead of one entry per vendor                     |
| `useDelegateVendor`                                          | `src/composables/useDelegateVendor.ts`                    | an optional provider id                                      |

**Removed**: `find_cli_delegate_provider` and `reduce_cli_delegate_duplicates` with their tests (FR-007), once no caller is left.

**New**: `src-tauri/src/providers/account_names.rs` (R5). The existing `free_name` helpers count file names up past files on
disk; a number that must never be reused while another account holds a higher one is a different rule.

## Stages

| Stage | Branch                     | Content                                                                                                  | Visible result                                                      |
| ----- | -------------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| A     | `feat/128-a-account-core`  | R1 to R5 in Rust; the settings pass the id of the one account they show                                  | none for one account; signing in, out and removing behave as before |
| B     | `feat/128-b-accounts-ui`   | the list, the view per account, "Add provider", search, program removal, agent actions                   | several accounts can be connected and managed                       |
| C     | `feat/128-c-account-names` | the account's name in chat, picker, errors, grants and profiles; two-device e2e; `DESIGN.md`, help texts | each place names the account                                        |

Stages A, B and C go into the same release. Without stage B a second account cannot be added here, but two devices can each
connect the vendor before they sync, and stage A keeps both rows while the settings still show one. Without stage C a person
can pick the wrong account (US2). Stage A changes how a sign-in is written, so it is merged only with the tests of SC-003.

## Risks

- **Devices with an older version** know one account per vendor. Receiving a second one does no harm, but what a person does
  there can: see [data-model.md](./data-model.md#a-device-with-an-older-version). It cannot be prevented from the new version;
  the release notes say to update every device before adding a second account.
- **An open sign-in must stay reachable.** Refusing a second sign-in (spec, edge cases) would otherwise lock the vendor. The
  view keeps offering the dialog of an open sign-in, and every way the program ends frees the vendor.
