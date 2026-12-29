# Tasks: Several accounts per provider

**Input**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md), [data-model.md](./data-model.md),
[contracts](./contracts/commands-and-actions.md), [quickstart.md](./quickstart.md)

`[P]`: can run in parallel with its neighbours. Tests go into separate files and say what they saw when they fail.

## Stage A: the account in the core (`feat/128-a-account-core`)

- [x] T001 [US2] `src-tauri/src/providers/account_names.rs` with tests: the name of a new account, and the pure function that
      resolves equal names (R5). Cases: gap after a removal, equal `created_at`, a person's own name ending in a number.
- [x] T002 [US1] `connect.rs`: move `DelegateConnectState` into `connect/state.rs` (500-line limit). One open sign-in per vendor
      with session id and target; a second is refused; `is_connecting` for a provider and for a vendor.
- [ ] T003 [US1] `cancel_cli_delegate_connect` ends Claude (drop the session) and Codex (cancel the process) as well. Test: after
      a cancel a new sign-in of the same vendor starts, and the program of the old one is gone.
- [x] T004 [US1] `connect/provider_row.rs`: write to the target. Tests: a new account leaves the first row byte for byte
      unchanged; a removed target fails and creates nothing; a target of another vendor is refused.
- [x] T005 [US1] `connect.rs`, `connect/claude_completion.rs`, `connect/abacus_command.rs`, `connect_abacus.rs`: take the target from
      the open sign-in; `providerId` in arguments and progress event; `submit_cli_delegate_code` without a name.
- [x] T006 [US1] `delegate_credential.rs`: field `account`; read, save and delete per account (R2). Tests: entry from before; `own` row
      without its entry; two rows with an empty marker (neither uses it); an older device's newer entry wins for its row only.
- [x] T007 [US1] `abacus/run_files.rs`, `abacus/spawn.rs`, `abacus_models.rs`: read the credential of the adapter's `provider_id`; error
      detail with the id (R7).
- [x] T008 [US3] `cli_tools/uses.rs`, `runtime.rs`: the lease carries the account; query per account and per vendor (R4).
- [ ] T009 [US3] `sign_out.rs`: one provider id. `mod.rs`: `delete_provider_in` deletes the entries of that account and is refused while
      the account is in use. Tests with two accounts for all three vendors (SC-002).
- [x] T010 [US2] `list_providers` returns resolved names; they are stored in `storage/maintenance.rs` at open and before a removal.
- [x] T011 [US4] Delete `find_cli_delegate_provider`, `reduce_cli_delegate_duplicates` and the tests that demand one row. Check by grep
      that no lookup by vendor is left except those that mean all accounts.
- [ ] T012 [US4] Tests that replay the writes of the older version (sign in, sign out, remove) on a vault with two accounts, as in the
      table of `data-model.md`.
- [ ] T013 [US1] Test for SC-001: stub programs record the sign-in they were given; alternating and parallel requests of two accounts,
      for all three vendors. Also check that the session of each run resolves the profile of its own account.
- [ ] T013a [US4] Upgrade test for SC-003: rows and entries as the present version writes them, one account per vendor; a request
      of each vendor gets its sign-in without a new one.
- [x] T014 Frontend kept working: `useProviders.ts`, `useDelegateVendor.ts`, `settingsActionHandlers.ts` pass the id of the account they
      show; regenerate the bindings; existing e2e `abacus-connect` and `provider-views` stay green.

## Stage B: the settings (`feat/128-b-accounts-ui`)

- [x] T015 [P] [US1] `src/lib/providers/rowState.ts` (`providerListEntries`) and `addChoices.ts`, with `check-provider-rows.ts` and
      `check-provider-search.ts`: a row per account, a vendor row without an account, every vendor offered.
- [x] T016 [US1] `useDelegateVendor.ts`: optional provider id; the open sign-in keeps its target; an open Claude Code or Codex sign-in is kept, the
      Abacus one is cancelled with its dialog or view (research R1); after a sign-in for a new account the view is replaced by the account's.
- [x] T017 [US1] `ProviderRoute.vue`, `VendorView.vue`, `ProvidersView.vue`, `AddSection.vue`: route by id or vendor key; show
      `provider.name`. An id that no longer exists leads back to the list.
- [x] T018 [US3] `StatusSection.vue`: account actions apart from program actions, the note, both questions; texts in `de.json` and `en.json`.
- [x] T019 [US3] `settingsActions.ts`, `settingsProviderActions.ts`, `settingsActionHandlers.ts`: the actions of the contract; `actions.*`
      titles; the check that they stay user only.
- [x] T020 [P] [US2] `useProviderSearchEntries.ts`, `searchEntries.ts`: one hit per account.
- [x] T021 [US1] [US3] e2e `provider-accounts` with the Abacus stand-in handing out a code per e-mail address: connect two, cancel a third,
      sign out of one, remove one; the other keeps its row and entry; the program stays.

## Stage C: the names everywhere (`feat/128-c-account-names`)

- [ ] T022 [US2] `MessageList.vue`: "answered by" with the account's name. `useErrorString.ts`: the account of a run's error.
- [ ] T023 [US2] `useModelInventory.ts`, the favorites and search results of the picker: the account's name on each entry when a vendor has
      more than one.
- [ ] T024 [US2] Go through every use of `chat.model.delegate.*` and every list of providers (extension grants, replacement
      question, agent profiles, usage of voice and task models) and show the account's name. Record the result in the pull request.
- [ ] T025 [US4] e2e with two devices: each connects an account before they sync; both list both, with different names and each with its own entry.
- [ ] T026 [P] `DESIGN.md` (view of a provider account), help texts, spec 121 FR-010, FR-025 and spec 096 FR-006 with a pointer to this spec;
      release note about older versions.
- [ ] T027 Manual run of [quickstart.md](./quickstart.md) with real accounts.

## Order

T001 → T010. T002 → T003, T004 → T005. T006 → T007, T009. T008 → T009. T011 to T014 after T009. Stage B after A, C after B.
Stages A, B and C go into the same release.

## Coverage

| Requirement    | Tasks                          |
| -------------- | ------------------------------ |
| FR-001, FR-007 | T004, T011, T012, T025         |
| FR-002, FR-003 | T002 to T005, T016, T021       |
| FR-004         | T006, T007, T013               |
| FR-005         | T006, T012                     |
| FR-006         | T008, T009, T018, T019, T021   |
| FR-008, FR-009 | T015 to T018                   |
| FR-010         | T001, T010, T017, T022 to T024 |
| FR-011         | T019                           |
