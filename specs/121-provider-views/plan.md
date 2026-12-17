# Implementation Plan: One view per provider in Settings → AI → Providers

**Branch**: `docs/121-provider-views` now (specs); the build starts on `feat/121-a-provider-views` (worktree
`.worktrees/121-a-provider-views`, created from the docs branch so the specs come along; it is rebased onto `main` once the
specs are merged) | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/121-provider-views/spec.md`. Spec [122](../122-cli-tool-versions/spec.md) (versions
newer than the tested ones) is planned separately; this plan leaves it a seam (R7).

## Summary

The "Providers" page stops being two stacked lists. It becomes one list of menu rows (a CLI vendor or an endpoint each) that
open a view of their own. The work is cut into six pull requests, each shippable alone. **Stage A is the first visible one and
is pure frontend**: the list with menu rows, the view of a subscription provider (status, setup, account, models) and the
move of every control from today's `DelegateRow` into it, with no backend change. The new capabilities (enabled switch,
display name, sign out, the endpoint view's edits, model hide/add, "Add provider") come in stages B to F, because each of
them needs a backend or data decision that Stage A does not.

Approach (reasons in [research.md](./research.md)):

- **Menu row = the existing `SettingsRow` with `to`** (R1). It already is a button with a chevron. The one real gap is a
  switch beside a navigating row, because a button must not contain a switch; `Row.vue` gains a `trailing` slot (Stage B).
- **State words come from one pure function** (R2). `DelegateRow`'s `lead`/`tail`/`line`/`notes` move to
  `src/lib/providers/rowState.ts`, so the row and the view's header say the same thing (FR-005), and a Node check proves it.
- **Per-vendor state moves into a composable** (R3). The six vendor-indexed maps and the handlers of
  `ConnectDelegateProvider.vue` become `useDelegateVendor(vendor)`; the list reads, the view acts.
- **One route, two views** (R4). `ai.providers.provider` already takes a free string; a dispatcher component picks the vendor
  view for `claude`, `codex`, `abacusai` and `ModelServerView` for an endpoint id.
- **Provider settings have a stable key independent of a connection row** (R5, Stage B): a CRDT-synced
  `provider_settings` record keyed by `cli:<vendor>` or `endpoint:<provider-id>` holds enabled and display name. CLI records
  exist before sign-in, so an unconnected vendor can be switched off or renamed; signing out does not remove its settings.
- **Seam for 122** (R7): the version rating and the update states are inputs of `rowState`, so 122 adds states, not a second
  mapping.

## Technical Context

**Language/Version**: TypeScript 6 (strict), Vue 3.5, Nuxt 4 SPA; Rust (Tauri 2) from Stage B

**Primary Dependencies**: `haex-ui` layer (`ShadcnSwitch`, `ShadcnAlertDialog*`, `UiButton*`, `UiInput*`, `UiDrawerModal`,
`UiProgress`), `@nuxtjs/i18n`, `vue-sonner`, `@iconify-json/lucide`, `haex_crdt` (Stage B). No new package.

**Storage**: Stage A none. Stage B: a synced `provider_settings` table with stable keys for vendors and endpoints, migration
`0080`; existing provider settings are backfilled. Stage E: hidden models in a vault preference, added models in the `models`
table (R6).

**Testing**: `node --test` check scripts: `scripts/check-provider-rows.ts` (new, `check:provider-rows`, one CI step),
`check-cli-tools.ts` (rewritten against the new files), `check-settings.ts` (new locations); `check:templates`,
`typecheck:scripts`, `lint`; Tauri e2e: `cli-tools-install` and `cli-tools-update` follow the controls into the view, one new
scenario `provider-views`; Rust tests next to their modules from Stage B (`*_tests.rs`).

**Target Platform**: desktop (Linux, macOS, Windows) and the phone (Android, iOS deferred). CLI vendors do not exist on the
phone (094 FR-016): there the list shows only endpoints and the not-on-this-device notice.

**Project Type**: desktop-app (Tauri) with a Nuxt SPA

**Performance Goals**: the list renders from data already loaded (`list_providers`, `cli_tools_status`); no new request on open
in Stage A; the model count of an endpoint row reuses the read the page makes today.

**Constraints**: no file over 500 lines (`.code-checks.json`; `settingsActions.ts` is over it and must not grow);
no inline success text (constitution ui-feedback); no host CLI lookup (094 FR-003); every user text in `de.json` and
`en.json`; compact window works without hover (FR-029).

**Scale/Scope**: three vendors, a handful of endpoints; six stages; about 14 new or changed frontend files in Stage A.

## Reuse

(Output of `/speckit-reuse-plan`, unchanged.)

### Reused as it is

- **Settings building blocks**: `SettingsGroup`, `SettingsRow` (`src/components/settings/Row.vue`: `to`, `inline`, slots
  `description` and `backdrop`), `SettingsField`, `SettingsSelect`.
- **Provider icons**: `providerIcon()` in `src/lib/models/providerIcon.ts` (spec 120), so the row shows the picker's mark.
- **CLI tool state in the frontend**: `useCliTools` (status, install, revert, cancel) and the pure functions of
  `src/lib/cli-tools.ts` (`installable`, `usable`, `updatable`, `revertible`, `installing`, `stateKey`, `phaseKey`,
  `isolationKey`).
- **Provider API**: `useProviders` (`listAsync`, `listModelsAsync`, `deleteAsync`, `onDelegateConnectProgress`,
  `unverifiedApprovalsAsync`) and the catalog actions `settings.delegate.refreshModels`, `connectProvider`, `submitCode`,
  `remove` (`src/lib/actions/settingsActions.ts:543-585`).
- **Sign-in dialogs**: `DelegateSignInDialog.vue`, `DelegateEmailDialog.vue`.
- **Route and registry**: `ai.providers.provider` (`registry.ts:209`, `appRoutes.ts:90`); its `:providerId` is already a free
  string, so a vendor key needs no registry change.
- **Also reused**: `onVaultTablesChanged`, `useErrorString`, the toast pattern; for Stage E `useModelFavorites`
  (`chat.model.favorites`); the model grouping and capability statements of `ModelServerView.vue` and `lib/models/servers.ts`.

### Extended

| What                                                                                                                                                            | Where                                                 | Gains                                                                                                                                    | Callers touched                                                                                |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `Row.vue`                                                                                                                                                       | `src/components/settings/Row.vue`                     | optional slot `trailing` beside the chevron (Stage B: the switch; not part of Stage A)                                                   | rows without the slot are unchanged; every `to` row in Settings                                |
| `DelegateRow.vue` (471 lines)                                                                                                                                   | `src/components/settings/DelegateRow.vue`             | state logic (`lead`, `tail`, `line`, `notes`) is drawn out to `src/lib/providers/rowState.ts`; the actions move into the view's sections | `ConnectDelegateProvider.vue`; `scripts/check-cli-tools.ts:343-426` (reads both files' source) |
| `ConnectDelegateProvider.vue` (403 lines)                                                                                                                       | `src/components/settings/ConnectDelegateProvider.vue` | the six per-vendor maps and all handlers move to `useDelegateVendor(vendor)`; the component is removed as a list                         | `ProvidersView.vue` only                                                                       |
| `ProvidersView.vue`                                                                                                                                             | `src/components/settings/ProvidersView.vue`           | one list of menu rows instead of two stacked sections                                                                                    | route `ai.providers`                                                                           |
| `ModelServersView.vue`                                                                                                                                          | `src/components/settings/ModelServersView.vue`        | its list goes into `ProvidersView`; its add form goes to "Add provider" (Stage F)                                                        | `ProvidersView.vue` only                                                                       |
| `ModelServerView.vue`                                                                                                                                           | `src/components/settings/ModelServerView.vue`         | the frame of the view: status, display name, connection, models (Stage D)                                                                | route `ai.providers.provider`                                                                  |
| `scripts/check-settings.ts`                                                                                                                                     | `scripts/check-settings.ts`                           | `LOCATION_PATHS` gets a vendor key for `ai.providers.provider`                                                                           | `check:settings`                                                                               |
| e2e `cli-tools-install`, `cli-tools-update`                                                                                                                     | `scripts/e2e/scenarios/`                              | test ids (`settings-row-cli-tool-*`, `cli-tool-install-*`, …) move into the view                                                         | both scenarios                                                                                 |
| `storage/providers.rs`, `providers/mod.rs:99`, the chat model catalog, the picker, extension grant lists (055), agent lists (021), `model_jobs/model_source.rs` | Rust and stores                                       | stable `provider_settings` rows for CLI vendors and endpoint ids; every list filters on `enabled` (Stage B, every call site by grep)     | Stage B                                                                                        |

### New

| What                                                                 | File                                                                                                                | Why nothing existing can be extended                                                                                |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| State to row text, tone, update mark (FR-005)                        | `src/lib/providers/rowState.ts` + `scripts/check-provider-rows.ts`                                                  | drawn out of `DelegateRow`, not a second copy; endpoints have no state logic today                                  |
| Provider row of the list                                             | `src/components/settings/ProviderRow.vue`                                                                           | `SettingsRow` covers the row; this is the thin shell that fills its slots the same way for a vendor and an endpoint |
| View of a subscription provider                                      | `src/components/settings/provider/VendorView.vue` + `StatusSection.vue`, `RuntimeSection.vue`, `AccountSection.vue` | `DelegateRow` is a row of buttons, not a page; sections are small for the 500-line limit                            |
| Route dispatcher                                                     | `src/components/settings/provider/ProviderRoute.vue`                                                                | the registry maps one component per location; it picks the vendor view or `ModelServerView` from the parameter      |
| New catalog actions (switch, display name, sign out, hide/add model) | `src/lib/actions/settingsProviderActions.ts`                                                                        | `settingsActions.ts` is at 598 lines and must not grow                                                              |
| `useDelegateVendor`                                                  | `src/composables/useDelegateVendor.ts`                                                                              | extracted from `ConnectDelegateProvider.vue`, not new logic                                                         |

## UI Building Blocks

(Output of `/speckit-design-plan`, unchanged.)

`DESIGN.md` does not list the settings blocks yet; the table is completed in the same change, otherwise a new block would sit
beside unnamed ones.

### Reused as it is

- `SettingsGroup`, `SettingsRow`, `SettingsField`, `SettingsSelect` for the list and the sections.
- `ShadcnSwitch`, `UiButton`, `UiButtonDelete`, `UiButtonInfo`, `UiButtonMenu`, `UiProgress`, `UiInput`, `UiInputPassword`.
- `ShadcnAlertDialog*` for the confirmations (remove, sign out), `UiDrawerModal` for the info.
- `DelegateSignInDialog`, `DelegateEmailDialog` for the sign-in.
- Feedback per `DESIGN.md` §6 and the constitution's ui-feedback: the changed state is the confirmation, errors are
  `toast.error`, a wrong input stands under its field, remove and sign out ask first and state the scope.

### Extended

| Block                        | Path                              | Gains                                                                                                   | Note                                                                                                                                                                   |
| ---------------------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SettingsRow`                | `src/components/settings/Row.vue` | slot `trailing` (the state mark now, the switch in Stage B), outside the click area of the row          | a `<button>` must not hold a switch, so with `trailing` the title and chevron are their own button and the slot is its sibling; rows without the slot stay as they are |
| `SettingsRow`                | same                              | the tone dot inside the `description` slot, always with its text                                        | no new block; colour never stands alone (`DESIGN.md` §7)                                                                                                               |
| `DESIGN.md` components table | `DESIGN.md`                       | rows for `SettingsGroup`, `SettingsRow` (`to`, `inline`, `trailing`), `SettingsField`, `SettingsSelect` | the settings blocks that were missing                                                                                                                                  |

### New

| Block                     | Where                                          | Why                                                                                                       | `DESIGN.md` line                                                                                                                                            |
| ------------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SettingsProviderRow`     | `src/components/settings/ProviderRow.vue`      | `SettingsRow` knows no provider mark, tone or update mark                                                 | "Provider row": icon from `providerIcon`, name, one state line with tone dot and text, optional update mark, chevron; the height is the same in every state |
| `SettingsProviderSection` | `src/components/settings/provider/Section.vue` | each view section has a title above a `SettingsGroup`; every page builds that with a hand-made `h2` today | "View section": title, optional header action, a group of rows                                                                                              |

**Layout** (new in `DESIGN.md` §5): "Provider view", `src/components/settings/provider/`: header (icon, name, version with
rating), sections in a fixed order, a back arrow to the list; one column on a compact window.

**Open points**: none against `DESIGN.md`. It does not decide a switch inside a clickable row; the plan decides it as above and
records it in the new section.

## Constitution Check

_GATE: passes before research; re-checked after design (below)._

| Rule (constitution fragment)                                                                                                                                                            | Status                                                                                                                |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| ui-feedback: success only as state, errors as toasts, wrong input under its field, no save buttons                                                                                      | Pass. Every setting applies on selection; remove and sign out are confirmation questions (a standing state, allowed). |
| ui-design: read `DESIGN.md`, reuse, add missing blocks to the shared components and to `DESIGN.md` in the same change                                                                   | Pass. Reuse and UI lists above; the `DESIGN.md` change is task T002 and comes before the pages.                       |
| speckit-workflow-adherence: reuse-plan and design-plan before the plan                                                                                                                  | Pass. Both ran and their output is in this file.                                                                      |
| graphify-first authoring                                                                                                                                                                | Pass. The reuse search started with `graphify query`; call-site greps follow it.                                      |
| no-local-absolute-paths, no-secrets-in-git                                                                                                                                              | Pass. Paths in this plan are repository-relative; the access key is write-only in the UI and never logged (FR-018).   |
| conventional commits, PR required for main, no squash merge                                                                                                                             | Applies to every stage: one PR per stage, merge commits.                                                              |
| project rules (memory and specs): specs in English; no agent attribution in commits; worktrees under `.worktrees/`; "HaexVault" in user texts; every call site; tests carry diagnostics | Pass; tasks name them.                                                                                                |
| 500-line limit                                                                                                                                                                          | Pass by construction: `DelegateRow` (471) is split, `settingsActions.ts` (598) does not grow.                         |

**Post-design re-check**: unchanged; the one new decision (switch beside a navigating row) is inside `ui-design` and is
recorded in `DESIGN.md`.

## Stages

| Stage | Pull request                | Spec                                                                                                            | Backend                                                                            | Visible result                                                                                                                               |
| ----- | --------------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **A** | `feat/121-a-provider-views` | US1, US2 without enabled, display name and sign out; FR-001 to FR-008, FR-012, FR-026 (route), FR-028 to FR-031 | none                                                                               | the new list; the view of Claude Code, Codex and Abacus AI with every control of today's row; endpoint rows open the unchanged endpoint page |
| B     | `feat/121-b-enabled-name`   | FR-013 to FR-016, FR-027 (these actions)                                                                        | migration `0080`, filter at every call site                                        | switch in the row, display name field                                                                                                        |
| C     | `feat/121-c-sign-out`       | FR-010                                                                                                          | command that clears a vendor's connection and its sign-in files, keeps the program | "Sign out"                                                                                                                                   |
| D     | `feat/121-d-endpoint-view`  | US3, FR-017 to FR-019                                                                                           | change address and key command                                                     | endpoint view with the same frame                                                                                                            |
| E     | `feat/121-e-models`         | US4, FR-020 to FR-024                                                                                           | `user_added` on models, hidden models preference                                   | the Models section                                                                                                                           |
| F     | `feat/121-f-add-search`     | US5, US6, FR-025, FR-026                                                                                        | none                                                                               | "Add provider", settings search, agent open                                                                                                  |

Stages D to F are planned in detail when B is merged (as the AI settings rework did for its stages 3 and 4), because they read
code that B changes (the provider payload, the catalog actions). Stage A is tasked below to the step.

### Stage A in order

1. `DESIGN.md`: the settings table rows and the two new blocks, the Provider view layout (T002).
2. `rowState.ts` and `check-provider-rows.ts`, drawn out of `DelegateRow` first, with the check green on today's behavior (T003).
3. `useDelegateVendor.ts` drawn out of `ConnectDelegateProvider.vue`; the old component still works on it (T004).
4. `ProviderRow.vue`, `Section.vue`, the three sections, `VendorView.vue`, `ProviderRoute.vue` (T006 to T013).
5. `ProvidersView.vue` switches to the list; `appRoutes.ts` points `ai.providers.provider` at the dispatcher (T009).
6. Delete `DelegateRow.vue`, `ConnectDelegateProvider.vue`, `ModelServersView.vue`'s list part, after the line-by-line check
   of SC-002 against the old components (T017).
7. Rewrite `check-cli-tools.ts` against the new files, move the e2e test ids, add `provider-views` e2e, i18n `de`/`en`,
   `check-settings` locations (T018 to T021).

## Project Structure

### Documentation (this feature)

```text
specs/121-provider-views/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── ui-contract.md
│   └── actions.md
├── checklists/requirements.md
└── tasks.md              # next: /speckit-tasks
```

### Source code (Stage A)

```text
src/
├── components/settings/
│   ├── ProvidersView.vue            # the list (changed)
│   ├── ProviderRow.vue              # new
│   ├── Row.vue                      # `trailing` slot
│   └── provider/
│       ├── ProviderRoute.vue        # dispatcher
│       ├── VendorView.vue
│       ├── Section.vue
│       ├── StatusSection.vue
│       ├── RuntimeSection.vue
│       └── AccountSection.vue
├── composables/useDelegateVendor.ts
└── lib/providers/rowState.ts
scripts/
├── check-provider-rows.ts           # new
├── check-cli-tools.ts               # follows the split
└── e2e/scenarios/provider-views.test.ts   # new
DESIGN.md
src/i18n/locales/{de,en}.json
```

**Structure Decision**: frontend only in Stage A, inside the existing `settings` component folder with a `provider/`
subfolder for the view, so `ProvidersView.vue` and the registry stay where they are. The pure state mapping sits in `lib/`
next to the other `lib/models` and `lib/cli-tools` functions so a Node check loads it without Vue or Tauri.

## Complexity Tracking

No constitution violations to justify. One deliberate size decision: the six-stage cut is more pull requests than the feature
needs in code, but stages B to E each change a different layer (migration, a Rust command, a data model) and are reviewed
better apart; Stage A alone gives the operator the live view the request was about.
