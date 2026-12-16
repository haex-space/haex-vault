---
description: 'Task list for the model picker dialog (spec 120)'
---

# Tasks: Model picker dialog in the chat composer

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/picker-contract.md](contracts/picker-contract.md), [quickstart.md](quickstart.md)

**Tests**: Included (spec SC-007). A test task comes before the task that makes it pass. The pure logic is checked by a Node
script, the flows by Tauri e2e scenarios.

**Organization**: by user story. US1 and US2 are both P1; US4 must land in the same pull request as US1, because US1
removes the profile select from the regular window (see Dependencies).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5 from the spec

## Notes for every task

- Work only in `.worktrees/120-model-picker` (branch `feat/120-model-picker`); never in the primary checkout.
- Start every search with graphify (`graphify query`, `graphify explain`), grep only to follow up.
- Run all tooling as `nix develop --command pnpm …` from the worktree.
- No source file over 500 lines. No literal colours: use theme tokens (`DESIGN.md` §2).
- Errors are toasts (`toast.error` from `vue-sonner`), never inline text; a setting applies on selection.
- User-facing text goes into `src/i18n/locales/de.json` and `en.json`; both files in the same task.
- Commits: English, short, conventional (`feat(chat): …`), no attribution lines.

## Phase 1: Setup

- [x] T001 In `.worktrees/120-model-picker` run `nix develop --command pnpm install --frozen-lockfile`, then the baseline
      `pnpm check:chat-model-search`, `pnpm check:fields`, `pnpm typecheck`, `pnpm lint`, and note any failure that exists
      before the change (so it is not blamed on this feature). Nothing is edited.

---

## Phase 2: Foundational (blocks every story)

**Purpose**: the shared type, the pure view function with its check, the design document rows and the locale keys.

- [x] T002 [P] Create `src/lib/models/types.ts` with the single `ModelEntry { id, name, disabled? }` and
      `ModelGroup { providerId, providerName, vendor?, models: ModelEntry[] }` (data-model.md). Pure file, no Vue import.
- [x] T003 [P] In `src/lib/models/search.ts` replace the local `ModelGroup` with `import type { ModelGroup } from './types.ts'`
      and `export type { ModelGroup } from './types.ts'` (so `scripts/check-chat-model-search.ts` keeps compiling).
      Behaviour unchanged.
- [x] T004 In `src/composables/useModelInventory.ts` replace the local `ModelGroup` type (line 15) with
      `import type`/`export type { ModelGroup, ModelEntry } from '~/lib/models/types'` and set `vendor`: `'local'` on the
      local group, the provider's `adapter` on connected `cli_delegate` groups, the vendor name on the not-connected and
      not-installed delegate groups, unset for `api_key` providers (research R4). Update the other importers of the old
      type (`ComposerSettingsPopover.vue`, `ComposerSettingsDrawer.vue`) to the new path. Depends on T002.
- [x] T005 [P] Create `src/lib/models/providerIcon.ts`: `providerIcon(vendor, providerName)` returns `{ icon: 'lucide:cpu' }`
      for `local`, `lucide:sparkles` / `lucide:terminal` / `lucide:bot` for `claude` / `codex` / `abacusai`, else
      `{ letter }` (first letter of the name, upper case, `?` for an empty name). Icon names are string literals (the
      icon bundle scan reads `.ts`). Constants `FAVORITES_ICON = 'lucide:star'`, `SETTINGS_ICON = 'lucide:plus'`.
- [x] T006 [P] Write `scripts/check-chat-model-picker.ts` first (it fails until T007). Cases, each a `test(...)`: favorites
      first in star order then group order; first five rows only, `hasMore`; `expanded` shows all; provider selection
      narrows; Favorites view lists all starred with no limit; search lists all matches across providers with
      `showProvider` and no shortcuts; `showProvider` only in Favorites view and search; shortcuts 1–5 on the first five
      counted rows only while the query is empty; placeholder entries (`delegate-x:not-installed`, `:not-connected`) and
      `disabled` entries after the real models, `starrable: false`, no shortcut, not counted toward five;
      unknown favorite ids skipped without error; `viewFavorites` (ids kept in the Favorites view after an unstar) keeps the
      row with `favorite: false`; `emptyReason` `no-favorites` and `no-match`; `shortcutTarget(rows, 3)` returns the id or
      `null`; `parseFavorites` for invalid JSON, non-array, non-string items, duplicates; `chosen` follows the model id.
      Also: `railEntries` (Favorites first, settings last, a provider whose models are all excluded has no entry);
      `initialSelection` (provider of the chosen model, else the first provider, FR-005); a non-empty query overrides the
      selection and clearing it returns to it (FR-010). Favorites store (`createFavoritesStore({ read, write, onChange, onError })`): a toggle before a successful `load()` is refused and writes nothing; after a failed `load()` it is
      refused and `onError` fired once; after a successful `load()` a toggle appends or removes and writes the whole list;
      a failed write restores the list as it was before that toggle and fires `onError` once; writes happen in call
      order; a second `load()` replaces the list. Load with Node type stripping like `scripts/check-chat-model-search.ts`.
- [x] T007 Create `src/lib/models/pickerOrder.ts` (pure, no Vue/Tauri; imports `filterModelGroups` from `./search.ts` and
      `isNotInstalledEntry` from `../cli-tools.ts`): `pickerView({ groups, favorites, viewFavorites?, selection, expanded, chosenId })`, `railEntries(groups)`, `initialSelection(groups, chosenId)`, `shortcutTarget(rows, n)`,
      `parseFavorites(raw)`, `isStarrable(entry)`; and `src/lib/models/favoritesStore.ts` (pure):
      `createFavoritesStore({ read, write, onChange, onError })` with `load()`, `toggle(id)`, `list`, `loaded`. Rules and
      output shapes: research R2, R3, data-model.md. Makes T006 pass. Depends on T002, T003, T006.
- [x] T008 Add `"check:chat-model-picker": "node --test scripts/check-chat-model-picker.ts"` to `package.json` and a step
      "Check chat model picker" (same `if` as the model-search step) after it in `.github/workflows/ci.yml`. Depends on T006.
- [x] T009 [P] Extend `DESIGN.md` (§4 Components, §5 Layouts): add rows for `ShadcnPopover*`
      (`haex-ui/components/shadcn/popover/`) and `UiDrawerModal` (`haex-ui/components/ui/drawer/modal.vue`) which are used but
      unlisted, and for the five new blocks `ChatModelPicker`, `ChatModelPickerBody`, `ChatModelPickerRail`,
      `ChatModelPickerList`, `ChatModelPickerReasoning` with the paths and states from plan.md "UI Building Blocks"; one
      layout note under the Chat workspace row (rail, list, panel; chips and a column on a compact window). No colour or length values.
      Note: the limit of FR-019 (two devices starring at the same moment keep the later write) is stated in one sentence in the `ChatModelPicker` row of `DESIGN.md`, so the documentation requirement is met outside the PR text.
- [x] T010 [P] Add the locale keys under `chat.composer.modelPicker` to `src/i18n/locales/de.json` and `en.json`: `title`,
      `rail.favorites`, `rail.settings`, `showMore`, `favoritesEmpty`, `favoritesError` (toast, load/save failure), `star`,
      `unstar`, `shortcut` (`Ctrl+{n}`), `reasoning.title`. The panel's managed and unknown texts reuse
      `chat.effort.managed` and `chat.effort.unknown`. Keep the existing `settingsPopover.modelSearch.*`, `profileLabel`,
      `chat.effort.*`, `chat.model.*`. German first, English matching.

**Checkpoint**: `pnpm check:chat-model-picker` and `pnpm check:chat-model-search` pass; `pnpm typecheck` passes with the moved type.

---

## Phase 3: User Story 1 — Pick a model and its level in one dialog (P1) 🎯 MVP

**Goal**: the regular-window picker with rail, list, reasoning panel; a model click keeps it open; a level click applies.

**Independent test**: with two providers, click a model of the second, click a level, read the trigger; Esc closes.

- [x] T011 [P] [US1] Create `src/components/chat/ModelPickerRail.vue`: props `entries` (favorites, providers with `vendor`/name,
      settings), `selection`; emits `select`, `openSettings`. Vertical icon column using `providerIcon`; the selected entry
      has `aria-current="true"` and a bar or fill (not colour alone); each entry has an accessible name; test ids
      `chat-model-rail-favorites`, `chat-model-rail-<providerId>`, `chat-model-rail-settings`.
- [x] T012 [P] [US1] Create `src/components/chat/ModelPickerList.vue`: props `rows` (`PickerRow[]`), `emptyReason`; emits
      `pick(modelId)`. One `<button data-testid="chat-model-row" :data-value="id" :aria-pressed="chosen">` per row inside a
      `role="group"`; shows name, provider name when `showProvider`; disabled rows `disabled`; no star, no "Show more" yet.
- [x] T013 [P] [US1] Create `src/components/chat/ModelPickerReasoning.vue`: props `effortState`, `choices`, `level`,
      `loadPending`; emits `update:level`. Renders nothing while `loadPending` or `hidden`; `managed` / `unknown` show
      `chat.effort.managed` / `chat.effort.unknown`; `selectable` lists "Auto" first (`data-value="auto"`) then the choices as `role="menuitemradio"`-style buttons with
      `aria-checked` and a check icon on the effective one, test ids per contract. Replaces the states of
      `ComposerEffortSelect.vue` (research R6).
- [x] T014 [US1] Create `src/composables/useModelPicker.ts`: given the groups, the chosen id and the favorites ref (empty
      for now), holds `selection` (initial from `initialSelection` on every open, FR-005), `query`, `expanded`, and exposes
      the `PickerView` computed from `pickerView` plus the rail `entries` from `railEntries`. No keyboard or favorites logic
      yet. Depends on T007.
- [x] T015 [US1] Create `src/components/chat/ModelPickerBody.vue`: lays out rail, list and reasoning panel in one row (regular
      layout only), takes the view and handlers from `useModelPicker` and emits `pick`, `update:effortLevel`,
      `openSettings`; leaves a `footer` slot. Depends on T011–T014.
- [x] T016 [US1] Create `src/components/chat/ModelPicker.vue`: the trigger button moved from
      `ComposerSettingsPopover.vue` (same `data-testid="chat-settings-trigger"`, `title`, `aria-label`, narrow-composer
      icon, 20-character truncation, effort label), `ShadcnPopover` + `ShadcnPopoverTrigger` + `ShadcnPopoverContent`
      (`side="top"`, `align="start"`, `data-testid="chat-model-picker"`) holding `ModelPickerBody`; props and events per
      contract. A model pick emits `update:modelId` and keeps the popover open, except the not-installed delegate
      (`isNotInstalledEntry`) which also closes it; the settings entry opens `/ai/providers` through
      `useAction('wm.app.open')` as `ModelSelection.vue` does and closes it. While `wm.compact`, still render the existing
      `ChatComposerSettingsDrawer` (replaced in US5). Depends on T015.
      Note (FR-026): the model parts are locked while `disabled` or `modelDisabled` is set; an already open picker is not closed when a pick starts a model load, its model rows lock (`aria-disabled`, still focusable) and the reasoning panel renders empty while `loadPending`. (Amended in Phase 9: the trigger now always opens, see T044.) Covered by the scenario `chat-model-picker-locked` in `chat-model-picker.test.ts`.
- [x] T017 [US1] In `src/components/chat/Composer.vue` render `ChatModelPicker` instead of `ChatComposerSettingsPopover`, passing
      `modelLoadPending` as `loadPending`; keep `offeredGroups`, `effortChoices`, `effortLabel`, `onPickModel` and the action
      wiring unchanged. Depends on T016.
- [x] T018 [US1] Update `scripts/e2e/scenarios/chat-model-search.test.ts` to the new picker: open with
      `chat-settings-trigger` only (no `#chat-model-popover`), find models with
      `[data-testid="chat-model-row"][data-value$=":<id>"]`; keep its search and keyboard assertions for T030.
- [x] T019 [US1] Create `scripts/e2e/scenarios/chat-model-picker.test.ts` (pattern: `chat-model-search.test.ts`): two providers
      via `ctx.provider`, open the picker, rail narrows the list, a model click keeps the picker open and the panel shows
      that model's levels, a level click changes the trigger text, Escape closes and returns focus to the trigger.
      Depends on T017.
      Note: the test file is split by the 500-line rule: `chat-model-picker.test.ts` (US1, inert trigger, US4 profile, US5 compact), `chat-model-picker-favorites.test.ts` (US2 favorites, US3 keyboard and limit), `chat-model-picker-sync.test.ts`; shared helpers in `scripts/e2e/lib/model-picker.ts`. The reasoning panel states are covered in `chat-model-picker`: the stand-in provider got an optional `capabilities` per model (`scripts/e2e/lib/provider.ts`), which gives `selectable`, `managed`, `unknown` and (no panel) hidden. The pending-load state (panel empty) is too short-lived for the harness and stays a manual check (quickstart step 3).

**Checkpoint**: US1 works on a regular window; the compact window still uses the old drawer.

---

## Phase 4: User Story 2 — Favorites and Ctrl+1…5 (P1)

**Goal**: stars, Favorites view, shortcuts, vault-wide sync, failure handling.

**Independent test**: star two models, reopen (both first in star order), Favorites view, Ctrl+2 chooses and closes.

- [x] T020 [US2] Create `src/composables/useModelFavorites.ts` (module-level state like `useFilesPrefs`), a thin wrapper
      around `createFavoritesStore` (T007): `read` through `usePreferences().getPrefAsync({ kind: 'vault' }, 'chat.model.favorites')` with `parseFavorites`, `write` through `setPrefAsync`, `onChange` into a `favorites` ref,
      `onError` into `toast.error(t('chat.composer.modelPicker.favoritesError'))`; `load()` once and again on
      `onVaultTablesChanged(['preferences'], …)`; expose `favorites`, `loaded` and `toggle(id)`. The store, not the
      composable, refuses a toggle before a successful read (C1/FR-018). Depends on T007, T010.
- [x] T021 [US2] Extend `useModelPicker.ts`: take favorites from `useModelFavorites`, pass them as `favorites` and a
      `viewFavorites` snapshot taken on open plus ids starred since (so an unstar keeps the row until close, FR-015),
      expose `toggleFavorite(id)`, `starsLocked` (`!loaded`) and `shortcutPick(event)` (Ctrl + `1`–`5`, no alt/meta/shift,
      empty query, uses `shortcutTarget`, calls `preventDefault`, returns the id to pick and signals "close", research R5).
      Depends on T020.
- [x] T022 [US2] In `ModelPickerList.vue` add the star button per starrable row
      (`data-testid="chat-model-star"`, `:data-value`, `aria-pressed`, `disabled` while the prop `starsLocked` is set,
      accessible name from `star`/`unstar`, visible on hover and keyboard focus of the row and always when set, click does
      not emit `pick`), the shortcut hint
      (`data-shortcut`, text from `shortcut`) and the empty-Favorites hint when `emptyReason === 'no-favorites'`
      (`favoritesEmpty`). Emits `toggleFavorite`. Depends on T021.
- [x] T023 [US2] In `ModelPickerBody.vue` and `ModelPicker.vue` wire `toggleFavorite`, the Favorites rail entry, and a `keydown`
      handler on the popover content that calls `shortcutPick`, emits `update:modelId` and closes the popover. Depends on T022.
- [x] T024 [US2] Extend `scripts/e2e/scenarios/chat-model-picker.test.ts`: star two models (picker still shows the chosen model
      unchanged), reopen and read the row order, open the Favorites rail entry, unstar one (row stays until close), press
      Ctrl+2 and expect the second row's model chosen and the picker closed, Ctrl+3 with fewer rows does nothing. Add
      `scripts/e2e/scenarios/chat-model-picker-sync.test.ts` (SC-004, US2-AC7): two devices of one vault through
      `ctx.group({ users: { anna: ['laptop', 'phone'] } })` as in `sync-two-devices.test.ts`; a star set on the laptop shows
      on the phone. The failure path (FR-018, SC-006) is verified by T006's store cases; the error toast is the manual step 7
      of the quickstart, not an e2e step. Depends on T023.

**Checkpoint**: favorites and shortcuts work; US1 still passes.

---

## Phase 5: User Story 3 — Find any model fast (P2)

**Goal**: five rows with "Show more", the search field, full keyboard operation.

**Independent test**: more than five models show five and "Show more"; typing filters across providers; arrows, Enter, Escape work.

- [x] T025 [US3] In `ModelPickerList.vue` add the "Show more" button (`data-testid="chat-model-show-more"`, label `showMore`) when
      `hasMore`, emitting `expand`; add the no-match text with `data-testid="chat-model-search-empty"` using
      `chat.composer.settingsPopover.modelSearch.noResults`. Depends on T022.
- [x] T026 [US3] In `ModelPickerBody.vue` add the search field: `UiInput type="search"` bound to `query`
      (`data-testid="chat-model-search"`, label `chat.composer.settingsPopover.modelSearch.placeholder`), above the list;
      `expanded` resets on every open. In `ModelPicker.vue` set `@open-auto-focus` on `ShadcnPopoverContent` to prevent the
      default and call the input's exposed `focus()`, except when `window.matchMedia('(pointer: coarse)').matches`. Depends on T025.
- [x] T027 [US3] In `useModelPicker.ts` add keyboard handling: ArrowDown from the search field moves focus to the first row
      button, ArrowUp/ArrowDown move between row buttons, typing a printable key while a row has focus moves focus back to
      the search field, Enter on a row picks (default button behaviour). Depends on T026.
- [x] T028 [US3] Extend `scripts/e2e/scenarios/chat-model-picker.test.ts` with one keyboard-only run (SC-005, FR-021): open the
      picker with Enter on the trigger, type in the search field, ArrowDown into the list, Enter chooses a model, Tab to a
      level and Space/Enter sets it, Tab to a star and Space toggles it, Escape closes with the focus on the trigger.
      Depends on T027.
- [x] T029 [US3] Extend `scripts/e2e/scenarios/chat-model-search.test.ts` with the search-field assertions it already had (focus
      on open on a pointer device, fuzzy typing `gpt4o`, no-match text, arrow keys, Escape returns focus) against the new
      markup, and `chat-model-picker.test.ts` with: six or more models show five rows and "Show more", activating it shows all,
      search results show the provider name and no `data-shortcut`. Depends on T028.

**Checkpoint**: the search scenario of spec 031 passes again on the new picker.

---

## Phase 6: User Story 4 — Profile select in the footer (P3)

**Goal**: the profile select keeps working, inside the picker. Lands in the same PR as US1.

**Independent test**: with two profiles, changing the profile in the footer updates the list while the picker stays open.

- [x] T030 [P] [US4] In `src/components/chat/ComposerProfileSelect.vue` drop the fixed `mb-4` class; no other change (the footer
      sets spacing).
- [x] T031 [US4] In `ModelPickerBody.vue` fill the `footer` area with `ChatComposerProfileSelect` (id `chat-profile-picker`,
      `:disabled`); it already hides itself with one profile. Depends on T030.
- [x] T032 [US4] Extend `chat-model-picker.test.ts`: with two profiles (create the second through the harness or the profile
      action `settings.agents.profiles.*` the way `scripts/e2e` scenarios of spec 083 do), open the footer select, choose the
      other profile, expect the picker still open and a model the profile excludes gone from the list; with one profile no
      select is shown. This is the check for research R1's risk (a nested select must not close the popover); if it does,
      add the `[data-reka-popper-content-wrapper]` guard to `@interact-outside` on `ShadcnPopoverContent`. Depends on T031.
      Note: the edge case 'the chosen model is excluded by a profile change while the picker is open: the panel keeps showing its levels' is asserted in `chat-model-picker-profile`. The nested-select risk (R1) could not be run here (no e2e build, see T041); the Reka version in use (2.12) treats a layer opened later in the DOM as nested, so no guard was added.

---

## Phase 7: User Story 5 — The same on a small screen (P3)

**Goal**: drawer with chips, list, levels section, footer; no shortcuts; old components removed.

**Independent test**: at compact width the picker is a drawer; choosing a model, a level and a star work by tap.

- [x] T033 [P] [US5] In `ModelPickerRail.vue` add the `compact` variant: a horizontal row of chips (icon or letter plus name,
      Favorites first), same events, same test ids and `aria-current`.
- [x] T034 [US5] In `ModelPickerBody.vue` add the `compact` prop: column layout (chips, search, list, reasoning section, footer),
      shortcut hints hidden (the list gets `showShortcuts=false`). Depends on T033.
- [x] T035 [US5] In `ModelPicker.vue` replace the temporary old-drawer branch with `UiDrawerModal` holding
      `ModelPickerBody compact`, title `chat.composer.modelPicker.title`; no search auto-focus (FR-024); no Ctrl handler;
      close the picker when `wm.compact` changes while it is open (edge case). Depends on T034.
- [x] T036 [US5] Delete `src/components/chat/ComposerSettingsPopover.vue`, `ComposerSettingsDrawer.vue` and
      `ComposerEffortSelect.vue`; remove the `ComposerSettingsPopover.vue` entry from `ALLOWED` in `scripts/check-fields.ts`;
      update the comment in `src/components/chat/ModelSelection.vue` (line 14) that names the removed popover;
      `grep` for the old names and for `#chat-model-popover`, `chat-settings-drawer` in `src/`, `scripts/` (no hits left
      outside `specs/`). Depends on T035.
- [x] T037 [US5] Cover the compact picker: if `scripts/e2e/lib` can set the window size, add compact steps to
      `chat-model-picker.test.ts` (drawer shown, chip narrows the list, tap chooses, no `data-shortcut`); otherwise record in
      the PR that quickstart step 6 is the manual check. Depends on T035.
      Note: `resizeAppWindow` sets the geometry of an inner window; `wm.compact` follows the application window's width (see `dock.test.ts`), so it does not produce the compact picker on a desktop run. The compact steps are the scenario `chat-model-picker-compact` with `needs: { phone: true }` and `phoneScreen: true` (runs in the Android legs); quickstart step 6 stays the manual check on a desktop.

---

## Phase 8: Polish and cross-cutting

- [x] T038 [P] Remove locale keys no longer used (`chat.composer.settingsPopover.title`, `.modelLabel`, `.effortLabel` if a
      `grep` over `src/` and `scripts/` finds no user), in `de.json` and `en.json`.
- [x] T039 Run `nix develop --command pnpm exec prettier --write specs/120-model-picker-redesign DESIGN.md src scripts package.json .github/workflows/ci.yml` limited to the files this change touched, then
      `pnpm format:check`.
- [x] T040 Run `pnpm lint`, `pnpm typecheck`, `pnpm typecheck:scripts`, `pnpm check:design`, `pnpm check:fields`,
      `pnpm check:chat-model-search`, `pnpm check:chat-model-picker`, `pnpm check:settings`; fix what this change broke, report
      what failed before it (T001).
- [ ] T041 Run `nix develop --command pnpm test:e2e` and confirm `chat-model-picker` and `chat-model-search` pass (no filter by
      name exists; the whole run is needed, or the CI shard that holds them).
      Not run: the e2e suite builds a debug Tauri application into a fresh `src-tauri/target` of this worktree, and the disk has about 13 GB free (99% used), less than that build needs. `pnpm check:e2e-lib` and `pnpm typecheck:scripts` pass; the new scenarios are typechecked and linted only.
- [ ] T042 Walk through `quickstart.md` "Manual check in the app" (steps 1–7) in `pnpm tauri:dev`, regular and compact width.
      Not run: needs the app (`pnpm tauri:dev`) and a person at the screen; not possible in this environment.
- [ ] T043 Check file sizes (`wc -l` on every new or changed source file, none over 500), refresh the code graph with
      `graphify update .` if the repository tracks `graphify-out`, and push the topic branch and open a pull request into
      `main` (constitution: no direct push to the default branch). PR text: what changed, the known limit that two devices
      starring at once keep the later list (FR-019), and the manual compact check if T037 had no e2e.
      Done: file sizes checked (all new and changed source files under 500 lines); `graphify-out` is git-ignored here, so no refresh was needed. Not done by instruction: push and pull request. PR text should carry: what changed, the FR-019 limit, and that the compact e2e runs only on a phone leg.

---

## Phase 9: Amendment 2026-12-17 (review in the running app)

**Purpose**: three changes the operator asked for while trying the picker. Spec FR-026, FR-028 and FR-029.

- [x] T044 Approval mode into the picker (FR-028): new `src/components/chat/PermissionModeSwitch.vue` (radiogroup, one option
      per mode with an icon, test ids `chat-permission-mode[-<mode>]`); `ModelPickerBody.vue` footer holds it next to the profile
      select; `ModelPicker.vue` and `Composer.vue` pass `permissionMode`, `permissionDisabled` and the update event;
      `PermissionPrompt.vue` loses its mode select (the approval dialogs stay). The trigger no longer goes inert (FR-026): the
      model rows, stars and levels lock, the picker opens.
- [x] T044a The approval control is a footer button that opens a popover with one icon per mode; a hover or focus previews the
      name and description of a mode without choosing it (`chat.permission.description.*`, de and en). The three texts share one
      grid cell, so the popover keeps one height. Wording follows the gate in `src-tauri/src/chat/tools/permission.rs`
      (Manual asks for everything, Auto lets reading and changing run and asks for risky actions, Plan lets only reading run).
- [x] T044b The reasoning panel has a state `none` for models of a vendor without any effort setting (`hasNoEffortSetting` in
      `pickerOrder.ts`, `abacusai` only; text `chat.composer.modelPicker.reasoning.none`), shown instead of "not known yet",
      which a refresh cannot fix. Checked by `check:chat-model-picker`.
- [x] T045 Trigger as in T3 Code (FR-029): `ModelPicker.vue` shows the provider's mark (`providerIcon`), the model name and the
      effort label, no dot and no chevron.
- [x] T046 E2E: `chat-model-picker-inert` becomes `chat-model-picker-locked` (the picker opens without a model, the approval mode
      can be changed). DESIGN.md row for `ChatPermissionModeSwitch`; spec, contract and quickstart amended.

---

## Dependencies and execution order

- **Phase 1** → **Phase 2** → stories. Phase 2 blocks everything.
- Inside Phase 2: T002 → T003, T004; T006 → T007 → T008; T005, T009, T010 are independent.
- **US1** needs Phase 2. **US2** needs US1 (it edits the same list, body, picker and composable). **US3** needs US2's list
  edits (T025 depends on T022). **US4** needs only US1's body (T031) and can run beside US3. **US5** needs US1 to US3 to be in
  place (it changes the same files and removes the old components).
- **Do not merge US1 without US4**: US1 removes the profile select from the regular window; US4 puts it back.
- **Do not merge before US5's T036**: until then two pickers exist in the tree.
- Files touched by several stories are edited one task at a time: `useModelPicker.ts` (T014, T021, T027),
  `ModelPickerList.vue` (T012, T022, T025), `ModelPickerBody.vue` (T015, T023, T026, T031, T034), `ModelPicker.vue`
  (T016, T023, T026, T035), `chat-model-picker.test.ts` (T019, T024, T028, T029, T032, T037).

## Parallel examples

```text
Phase 2:  T002 ‖ T005 ‖ T009 ‖ T010      then T003 ‖ T004 after T002;  T006 → T007 → T008
US1:      T011 ‖ T012 ‖ T013             then T014 → T015 → T016 → T017 → T018 ‖ T019
US3/US4:  T030 can run while T025–T029 are in progress (different files)
US5:      T033 first, then T034 → T035 → T036 → T037
Polish:   T038 ‖ T039, then T040 → T041 → T042 → T043
```

## Implementation strategy

1. **MVP = Phase 1, 2, US1 + US4.** A working picker on the regular window with levels and profile; the compact window keeps
   its old drawer. Stop and check here: `chat-model-picker` e2e (T019, T032), search scenario (T018).
2. Add **US2** (favorites, shortcuts), then **US3** (search and "Show more"), checking after each.
3. Add **US5** last, because it deletes the old components, then Polish.
4. One pull request for all of it (the removal in T036 makes a partial merge unsafe), with the commits kept per story so
   review can follow them.
