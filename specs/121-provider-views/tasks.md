---
description: 'Task list for the provider views (spec 121), Stage A in full'
---

# Tasks: One view per provider in Settings → AI → Providers

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/ui-contract.md](contracts/ui-contract.md), [contracts/actions.md](contracts/actions.md), [quickstart.md](quickstart.md)

**Tests**: Included (spec SC-008). A check task comes before the task that makes it pass. Pure logic is checked by Node
scripts, the flows by Tauri e2e scenarios.

**Organization**: Stage A is in full detail below (US1 and US2 of the spec, without the enabled switch, the display name and
the sign-out). Stages B to F are one line each at the end; they are tasked when B is merged (plan.md "Stages").

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 (list) or US2 (view) from the spec

## Notes for every task

- Work only in `.worktrees/121-a-provider-views` (branch `feat/121-a-provider-views`); never in the primary checkout.
- Start every search with graphify (`graphify query`, `graphify explain`), grep only to follow up.
- Run all tooling as `nix develop --command pnpm …` from the worktree.
- No source file over 500 lines (`.code-checks.json`); `src/lib/actions/settingsActions.ts` must not grow.
- No literal colours: theme tokens (`DESIGN.md` §2). Status is never colour alone: a tone dot always has its text.
- Errors are toasts (`toast.error` from `vue-sonner`), never inline text; a setting applies on selection; no success lines.
- User-facing text goes into `src/i18n/locales/de.json` and `en.json`, both in the same task; product name "HaexVault",
  vocabulary "Anbieter", "Abo".
- Commits: English, short, conventional (`feat(settings): …`), no attribution lines.

## Phase 1: Setup

- [x] T001 Create the worktree `.worktrees/121-a-provider-views` from `docs/121-provider-views`
      (`git worktree add .worktrees/121-a-provider-views -b feat/121-a-provider-views --no-track docs/121-provider-views`),
      run `nix develop --command pnpm install --frozen-lockfile` (a real install, no symlinked `node_modules`), then the
      baseline `pnpm check:cli-tools`, `pnpm check:settings`, `pnpm check:templates`, `pnpm typecheck:scripts`, `pnpm lint`,
      and write down any failure that exists before the change. Nothing is edited.

---

## Phase 2: Foundational (blocks both stories)

- [x] T002 In `DESIGN.md` add to the components table the rows for `SettingsGroup`, `SettingsRow` (`to`, `inline`, slots
      `description` and `backdrop`), `SettingsField`, `SettingsSelect`, `SettingsProviderRow` ("Provider row") and
      `SettingsProviderSection` ("View section"), each with its source path, and add the layout "Provider view" to §5
      (header, sections in fixed order, back arrow, one column on a compact window). Values stay in the code. This task comes
      before any page that uses the blocks (constitution: ui-design).
- [x] T003 [P] Write `scripts/check-provider-rows.ts` first (red): for every state of the table in research R2 and for the
      wording of today's `DelegateRow` (`lead`, `tail`, `notes` for `not_installed` with and without size, `installing`,
      `installed` with version, `update_available`, `needs_reinstall`, `unsupported`, `no_tested_version`, connected,
      not connected, connecting, previous version, outdated, untested), assert the tone and the text key. Then add
      `src/lib/providers/rowState.ts` (no Vue, no Tauri; types written out locally like `src/lib/cli-tools.ts`) until it is
      green. Add the script `check:provider-rows` to `package.json` and one CI step after `check:chat-model-search` in
      `.github/workflows/ci.yml`.
- [x] T004 [P] (done as a new composable; the old component was deleted in T015 instead of rewired) Draw the six vendor-indexed maps and the handlers `onConnect`, `onSubmitEmail`, `onSubmitCode`,
      `onRefreshModels`, `onRemove`, the connect-progress listener, the Abacus cancel-on-close watch and the
      `onBeforeUnmount` cleanup out of `src/components/settings/ConnectDelegateProvider.vue` into
      `src/composables/useDelegateVendor.ts` (state for one vendor, data-model "Vendor view state"). Rewire
      `ConnectDelegateProvider.vue` onto it with no visible change. The listener must exist once per open view; the Abacus
      cancel behavior stays as it is. Checkpoint: `pnpm check:cli-tools` green.
- [x] T005 (`rowState` is used by the new rows and the view; the old row was deleted in T015) Make `src/components/settings/DelegateRow.vue` use `rowState` for `lead`, `tail`, `line`, `notes` and `stateText`
      (delete the local copies). No visible change. Checkpoint: `pnpm check:cli-tools` and `pnpm check:provider-rows` green.

**Checkpoint**: the old page works unchanged on the new pure function and the new composable.

---

## Phase 3: User Story 1 - See every provider as a menu row and open its view (Priority: P1)

**Goal**: one list of menu rows; a click opens the provider's view (here: header and status).

**Independent Test**: with one connected vendor, one not installed and one endpoint, the list shows each with the right state
line and no action button; each row opens its view; the back arrow returns.

- [x] T006 [P] [US1] Add `src/components/settings/ProviderRow.vue` (`SettingsProviderRow`): a `SettingsRow` with `to`,
      the icon from `providerIcon`, the title, the state line from `rowState` (tone dot plus text, update mark when
      `updateMark`), a fixed height in every state, `truncate` with the full text in `title`. Keep the test ids
      `settings-row-cli-tool-<vendor>` and `cli-tool-line-<vendor>` for a vendor and `model-server-row` for an endpoint. Text
      keys under `settings.providers.row.*`.
- [x] T007 [US1] Add the pure list builder `providerListItems(...)` to `src/lib/providers/rowState.ts` (order: vendors in
      catalog order, endpoints by name, then the local-models row; vendors omitted when the device cannot run delegates) and
      cover it in `scripts/check-provider-rows.ts` (written first).
- [x] T008 [US1] Rewrite `src/components/settings/ProvidersView.vue` as the list: one `SettingsGroup` of `SettingsProviderRow`s
      from `useDelegateVendor`, `useCliTools` (started and stopped with the view), `useProviders.listAsync` and
      `listModelsAsync` for the endpoint counts; keep `SettingsNotOnThisDevice` when `capabilities.cliDelegates === false`;
      refresh on `onVaultTablesChanged(['providers', 'models'])`. The endpoint rows link to `/ai/providers/<id>`, vendor rows
      to `/ai/providers/<vendor>`, the local row to `/ai/local`. Drop the two stacked headings.
- [x] T009 [US1] (not built: `SettingsGroup :label` is already the titled section; no `Section.vue`, no DESIGN.md row) Add `src/components/settings/provider/Section.vue` (`SettingsProviderSection`: title, optional header action,
      a `SettingsGroup` below), `StatusSection.vue` (the full state line, the standing notes of `rowState.notes`, the isolation
      level via `isolationKey`, the approvals-unverified sentence under test id `delegate-approvals-unverified-<vendor>`,
      the not-on-this-device notice) and `VendorView.vue` (header: icon, name, installed version; the sections in the order of
      the UI contract; at this task only Status). Add `ProviderRoute.vue` that opens `VendorView` for `claude`, `codex`,
      `abacusai` and `ModelServerView` for anything else, and point `ai.providers.provider` in
      `src/components/wm/appRoutes.ts` at it. Add the vendor key to `LOCATION_PATHS` in `scripts/check-settings.ts`
      and keep `pnpm check:settings` green.

**Checkpoint**: US1 is testable: list, row click, status view, back. The install and sign-in controls are still on the old
components, which are not yet reachable; T010 to T013 move them before the PR is opened.

---

## Phase 4: User Story 2 - Configure a subscription provider in its view (Priority: P1)

**Goal**: every control of today's row exists in the view with the same behavior, guardrails and confirmation questions
(FR-008, SC-002).

**Independent Test**: in a vault with Codex not installed, install, sign in, refresh models, update (stand-in host), go back,
remove; after each step the view and the row show the new state.

- [x] T010 [US2] Add `src/components/settings/provider/RuntimeSection.vue`: Environment row ("This device", read-only);
      Runtime row with install (size note before the click), progress via `UiProgress` backdrop and the speed line, cancel,
      update, go back (`revertible`), remove program and connection behind an `ShadcnAlertDialog` that names the scope; the
      info drawer (`UiDrawerModal`) of today's `DelegateRow` with state text, isolation and the previous version. Same test ids
      as today (`cli-tool-install-*`, `cli-tool-cancel-*`, `cli-tool-update-*`, `cli-tool-revert-*`, `cli-tool-remove-*`,
      `cli-tool-info-*`). Actions go through `useCliTools` and `useDelegateVendor`; failures are toasts with the fixed ids the
      code uses today.
- [x] T011 [US2] Add `src/components/settings/provider/AccountSection.vue`: connect or reconnect
      (`cli-delegate-connect-<vendor>`, disabled while connect is blocked), "Show sign-in" while a sign-in runs, and the two
      dialogs (`DelegateSignInDialog`, `DelegateEmailDialog`) bound to `useDelegateVendor`. The section says what is missing
      instead of vanishing while the program is not installed.
- [x] T012 [US2] Add `src/components/settings/provider/ModelsSection.vue`: the number of models of the vendor's provider and
      the "Refresh models" action (`settings.delegate.refreshModels`, `refreshFailed` toast); the section says "connect first"
      while no provider is stored.
- [x] T013 [US2] Compose the sections in `VendorView.vue` in the order Status, Setup, Account, Models; on a compact window they
      stack in one column; the header carries the back arrow of the settings location. Put every new text key into
      `src/i18n/locales/de.json` and `en.json` (`settings.providers.view.*`), reusing the existing `settings.cliTools.*` and
      `settings.cliDelegate.*` keys instead of copying them.
- [x] T014 [US2] Write `specs/121-provider-views/checklists/old-controls.md` listing every control, notice and test id of
      `DelegateRow.vue`, `ConnectDelegateProvider.vue` and `ModelServersView.vue`'s list part and where each lives now (SC-002).
      Walk it line by line against the code; a control without a new home is a bug to fix before T015.
- [x] T015 [US2] Delete `src/components/settings/DelegateRow.vue`, `ConnectDelegateProvider.vue` and the list part of
      `ModelServersView.vue` (its add form stays reachable until Stage F: keep it as a section at the end of
      `ProvidersView.vue` under the heading "Add a server" so no function is lost). `pnpm check:templates` and
      `pnpm typecheck:scripts` green.

**Checkpoint**: US1 and US2 together are the Stage A result.

---

## Phase 5: Polish and proof (Stage A)

- [x] T016 Rewrite the assertions of `scripts/check-cli-tools.ts` that read the source of `DelegateRow.vue` and
      `ConnectDelegateProvider.vue` (lines 343 to 426 at the time of planning) to read the new files, keeping every property
      they proved (one connect button per vendor, remove disabled while connecting, the Abacus cancel on close, the
      approvals-unverified sentence, `data-testid`s). Keep the file under its baseline of 773 lines.
- [x] T017 [P] Follow the controls into the view in `scripts/e2e/scenarios/cli-tools-install.test.ts` and
      `cli-tools-update.test.ts`: open the vendor's row first, then use the same test ids. Tests carry diagnostics: a failure
      names the visible state line it saw.
- [x] T018 [P] Add `scripts/e2e/scenarios/provider-views.test.ts`: the list shows the three vendors in their states and no row
      has an action button; a vendor row opens its view and back returns; an endpoint row opens the endpoint page; a compact
      window has no horizontal overflow. Register it where the other scenarios are listed.
- [x] T019 Run the full set, then run `pnpm typecheck`; every failure is read and fixed, none skipped. Run `pnpm check:fields`
      if the forms changed. Commands: `pnpm check:provider-rows`, `pnpm check:cli-tools`, `pnpm check:settings`,
      `pnpm check:templates`, `pnpm typecheck:scripts`, `pnpm lint`.
- [ ] T020 Live check (operator request): start `pnpm tauri:dev:cuda` from the worktree in the nix dev shell (fetch nothing on
      the host; the first start can fail on Vite dependency optimization, restart once or twice), open Settings → KI → Anbieter
      and walk steps 1 to 6 of `quickstart.md`. From then on the worktree is hands-off for edits until the operator is done.
- [ ] T021 Push the branch with the `haex-space` token recipe, open the PR against `main` (title `feat(settings): provider list
and views, stage A (spec 121)`), run `gh workflow run ci.yml --ref feat/121-a-provider-views` for the e2e scenarios, and
      trigger CodeRabbit if the diff is over 1000 lines. The operator merges.

---

## Dependencies and order

- T001 → T002 → T003/T004 in parallel → T005 → Phase 3 → Phase 4 → Phase 5.
- Inside Phase 3: T006 and T007 can run in parallel, T008 needs both, T009 needs T008's data hooks.
- Inside Phase 4: T010, T011 and T012 touch different files and can run in parallel; T013 needs all three; T014 needs T013;
  T015 needs T014.
- T016 needs T015. T017 and T018 can run in parallel after T015.
- Stage A is **one pull request** (T015 deletes the old components, so a partial merge is unsafe); commits are kept per story
  so review can follow them.

## MVP

US1 alone (T001 to T009) is the smallest thing that can be seen. The operator's live check (T020) is after T015, because only
then does the view hold every control.

## Later stages (one line each; tasked when Stage B is merged)

- **B** `feat/121-b-enabled-name` (built; stacked on A): `Row.vue` `trailing` slot; migrations `0080_providers_enabled` and
  `0081_providers_display_name` (one statement each) with `HAEX_TRIGGER_VERSION` 51; `Provider.enabled` / `display_name`,
  `shown_name()`; commands `set_provider_enabled`, `set_provider_display_name`; the `enabled` filter where a provider is offered
  or contacted (`model_jobs::candidates::job_models` for extension grants and agents, `refresh_all`, `load_api_key_model`, the
  chat model inventory); actions `settings.provider.setEnabled`, `settings.provider.setDisplayName` in
  `settingsProviderActions.ts`; the switch (first on the row, moved at the operator's request in stage F to the end of the Status row of the view: `provider/EnabledSwitch.vue`), the display name row in the vendor view and the endpoint view; e2e
  `provider-enabled`. The profile page (083) still lists a switched-off provider's models so a person can move them; they
  are offered to nothing.
- **C** `feat/121-c-sign-out` (built; stacked on B): command `sign_out_cli_delegate` (`providers/sign_out.rs`: credentials
  NULL, Abacus password-manager entry deleted, cached models emptied, row and program kept; refused while a request or a
  sign-in of the vendor runs); action `settings.provider.signOut` (guardrails, user only); a "Sign out" button with
  confirmation in the Status row, shown while connected; "connected" now means a stored row **with** credentials; e2e step in
  `abacus-connect`.
- **D** `feat/121-d-endpoint-view` (built; stacked on C): command `set_provider_connection` (`providers/set_connection.rs`:
  address validated as the add form does, key replace or `clear_key`, then a read of the models; a failed read keeps the earlier
  models and comes back as `refreshError`; a switched-off endpoint is changed but not contacted); action
  `settings.provider.setConnection` (guardrails, user only); `provider/EndpointStatusSection.vue` (status line, refresh and
  delete in one row, display name, then `EndpointConnectionRows.vue`: address and write-only key); the remove dialog names
  grants and profile membership (FR-019); `useEndpointConnection`; e2e `provider-connection`. Removing a provider of any
  kind and signing out of a subscription provider (stage C's command, wired here) both call
  `providers/delete_cleanup.rs` (FR-019): model rows, grants, default model, profile membership and favorites go in the
  same transaction, chat history stays. The models list below stays as it was until stage E.
- **E** `feat/121-e-models` (built; stacked on D): the Models section for vendor and endpoint views (`provider/ModelsList.vue`,
  `ModelListRow.vue`, `ModelCapabilityControls.vue`, `AddModelForm.vue`; pure order, filter and counts in
  `lib/providers/modelList.ts`, `pnpm check:provider-models`); commands `set_provider_models_hidden`, `add_provider_model`,
  `rename_provider_model`, `remove_provider_model` (`providers/provider_models.rs`); hidden list in the preference
  `providers.hidden_models.<providerId>` (`storage/hidden_models.rs`), added models as `source_kind = 'user_added'` (no
  migration), kept by `replace_provider_models` and deleted with the provider by `delete_provider_models` (with the hidden
  list, `hidden_models::forget_provider`; FR-019); hidden models filtered in `useModelInventory` and `job_models`; actions
  `settings.provider.setModelsHidden` (agent callable) and `addModel`, `renameModel`, `removeModel` (user only); e2e
  `provider-models`.
- **F** `feat/121-f-add-provider` (built; stacked on E): `provider/AddSection.vue` (the row "Add provider": the vendors not
  connected yet, from `lib/providers/addChoices.ts`, and "OpenAI-compatible server") and `provider/AddEndpointForm.vue` (the
  former `ModelServersAddForm.vue`, now a form behind that row with Cancel; ids `provider-add-*`); the settings search finds
  the provider views by name and maker (`lib/providers/searchEntries.ts`, `useProviderSearchEntries`, an `extras` argument of
  `searchSettings`: the registry location has a route parameter and so no keywords of its own); `wm.app.open` already reaches
  `/ai/providers/<vendor or id>` through the registry pattern, now covered by `pnpm check:provider-search`; e2e
  `provider-add`.
