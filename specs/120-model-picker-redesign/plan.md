# Implementation Plan: Model picker dialog in the chat composer

**Branch**: `feat/120-model-picker` (worktree `.worktrees/120-model-picker`) | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `/specs/120-model-picker-redesign/spec.md`

## Summary

The composer's model popover (three stacked selects) and its mobile drawer are replaced by one picker: a provider rail,
a searchable model list with favorites and a five-row default view, a reasoning panel for the chosen model, and the
profile select in a footer. Pure frontend work: no Rust change, no migration, no new dependency.

Approach (reasons in [research.md](./research.md)):

- **One body, two shells** (R1). A single picker body (rail, list, panel, footer) sits in `ShadcnPopover` on a regular
  window and in `UiDrawerModal` on a compact one, instead of two components that duplicate the markup. The old code
  hand-rolls the popover (positioning, outside click, Escape, resize listeners); `ShadcnPopover` already does all of it.
- **Ordering and shortcuts as a pure function** (R2). Favorites first, five visible rows, provider filter, search,
  placeholder entries and shortcut mapping live in `lib/models/pickerOrder.ts` (no Vue, no Tauri), so a Node check
  proves them without a browser.
- **Favorites in the existing vault preferences** (R3). Key `chat.model.favorites`, JSON list, scope `vault`. ADR 0001
  makes vault-scope rows CRDT-synced; the `preferences` change event refreshes other devices live. No new table.
- **The reasoning panel reads the chat's existing effort state** (R6). Because it only ever shows the chosen model, the
  state `useReasoningPreference` already keeps for the displayed model serves it as it is.
- **Icons** (R4). Lucide for the generic ones, two vendor logos as a bundled custom collection, a letter for any other provider.

## Technical Context

**Language/Version**: TypeScript 6 (strict), Vue 3.5, Nuxt 4 SPA; Rust untouched

**Primary Dependencies**: `reka-ui` through the haex-ui layer (`ShadcnPopover*`, `UiDrawerModal`, `UiInput`, `UiSelect`),
`fuse.js` (existing, through `filterModelGroups`), `@nuxtjs/i18n`, `vue-sonner`, `@iconify-json/lucide` (existing). No
new package.

**Storage**: one existing vault preference row, `chat.model.favorites` (`preferences` table, vault scope, CRDT-synced).
The per-model reasoning preference (`chat.reasoning_option.<modelId>`) is unchanged.

**Testing**: `node --test` for the pure ordering function (`scripts/check-chat-model-picker.ts`, new script
`check:chat-model-picker`, one CI step like `check:chat-model-search`); the existing `check-fields.ts` allowlist loses
one entry; one rewritten and one new Tauri e2e scenario (`scripts/e2e/scenarios/`); `pnpm lint`, `pnpm typecheck`,
`pnpm typecheck:scripts`, `pnpm format:check`, `pnpm check:design`. All run through
`nix develop --command` (constitution: Nix devShell).

**Target Platform**: Tauri desktop (Linux, macOS, Windows) and Android (compact drawer).

**Project Type**: desktop-app (Nuxt SPA in Tauri); frontend only.

**Performance Goals**: opening the picker and every keystroke in the search show the result without a visible pause for the
list sizes in use (tens of models); no debounce, no virtualisation (`filterModelGroups` already rebuilds its index per
keystroke).

**Constraints**: every source file under the 500-line boundary (the old popover was 392); user-facing text in `de.json` and
`en.json`; errors as toasts, no inline status lines (constitution: UI feedback); a setting applies on selection, no
save button; no literal colours (`DESIGN.md` §2); `ModelSelection.vue` (apart from one comment) and the permission control untouched.

**Scale/Scope**: about 10 files added or changed in `src/`, 3 removed, 3 test files, `DESIGN.md`, two locale
files.

## Constitution Check

Gates from `.specify/memory/constitution.md` and `.spaex/constitution.md`:

| Gate                                                                                                                                      | Result                                                                                                                                                                                                                                                        |
| ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                                                                                                                      | Pass: favorites are model ids.                                                                                                                                                                                                                                |
| II. No local absolute paths in versioned config                                                                                           | Pass: no config change.                                                                                                                                                                                                                                       |
| III–V. Identity, pinned cross-repo refs, opt-in sources                                                                                   | Pass: no external reference added.                                                                                                                                                                                                                            |
| VII. Relay unavailability never blocks local work                                                                                         | Pass: favorites are a local preference write; sync is the existing path.                                                                                                                                                                                      |
| Worktree + topic branch + PR                                                                                                              | Pass after correction: the spec files were first written in the primary checkout; they were moved into `.worktrees/120-model-picker` (branch `feat/120-model-picker`) before the plan. A PR carries the change.                                               |
| ui-design: read `DESIGN.md`, use named blocks, extend before adding, new blocks into shared components and `DESIGN.md` in the same change | Pass: see "UI Building Blocks". The shared layer is a separate repo; app-level shared blocks live in `src/components/<area>/` as `SettingsLogEntry` does. `ShadcnPopover*` and `UiDrawerModal` are used already but missing from `DESIGN.md`; they are added. |
| UI feedback (toast for errors, no inline success text, apply on selection)                                                                | Pass: a favorites failure is a `toast.error`; starring, choosing and level changes apply at once and show their state.                                                                                                                                        |
| Reuse before new code (`plan-reuse`)                                                                                                      | Pass: see "Reuse".                                                                                                                                                                                                                                            |
| Run tooling in the Nix devShell; Prettier on every touched Markdown/JSON                                                                  | Applies to tasks and quickstart.                                                                                                                                                                                                                              |
| speckit workflow (specify, clarify, plan, tasks, analyze)                                                                                 | Followed; `analyze` after `tasks`.                                                                                                                                                                                                                            |

Re-check after design: no new violation. No complexity justification needed.

## Reuse

**Reused as it is**

- `filterModelGroups` (`src/lib/models/search.ts:25`): fuzzy search over provider and model name, order-preserving, keeps
  each model object (so `disabled` survives).
- `useModelsStore` fields `displayModelId`, `displayModelName`, `modelGroups`, `modelLoadPending`, `effortLevel`,
  `effortOptions`, `effortState` (`src/stores/models.ts`), read in `Composer.vue:66-74`.
- Actions `chat.model.select` and `chat.reasoning.set` (`src/lib/actions/chatActions.ts:319,334`, handlers in
  `src/stores/chatActionHandlers.ts:35,47`) through `useAction` as in `Composer.vue:76,92`.
- `onPickModel` and its not-installed branch (`Composer.vue:83-91`) with `isNotInstalledEntry`
  (`src/lib/cli-tools.ts:171`).
- Active-profile logic: `useAgentProfilesStore().unavailableModelIds` (the `offeredGroups` computation in
  `Composer.vue:97-110`) and `useAgentProfileActivation`, `profileLabel` (`ComposerProfileSelect.vue`).
- `usePreferences().getPrefAsync/setPrefAsync` with `{ kind: 'vault' }` (`src/composables/usePreferences.ts:28,35`);
  backend `get_pref`/`set_pref` accept the key because it contains a dot (`preferences.rs:67`).
- `onVaultTablesChanged(['preferences'], …)` (`src/composables/useVaultData.ts:51`), the pattern `stores/contacts.ts:72` uses.
- `useWindowManagerStore().compact` for the regular/compact split (as in `ComposerSettingsPopover.vue:35`).
- `UiDrawerModal` (compact shell), `ShadcnPopover`, `ShadcnPopoverTrigger`, `ShadcnPopoverContent`
  (`haex-ui/components/shadcn/popover/`), `UiInput` (search; exposes `focus()`), `UiSelect` (profile).
- The search focus rules of `ComposerSettingsPopover.vue:57-100` (`hasTouchScreen`, no focus on touch), carried over as
  behaviour, not as code: with a plain input outside a Reka Select most of that workaround is no longer needed.
- Existing i18n keys `chat.composer.settingsPopover.*`, `chat.effort.*` and `chat.model.*` where they still fit.

**Extended**

- `ModelGroup` (three copies: `composables/useModelInventory.ts:15`, `lib/models/search.ts:6`,
  `ComposerSettingsPopover.vue:6`): one definition in the new `src/lib/models/types.ts`, gaining optional `vendor`
  (the icon key: `'local'`, a delegate adapter name, or absent) and `disabled` on its models (already on the inventory
  copy). `useModelInventory.ts` re-exports it and sets `vendor` where it builds the groups (`:105-200`); the other two
  copies go. Callers: `Composer.vue`, the removed popover and drawer, `search.ts`, `scripts/check-chat-model-search.ts`
  (type import only, unchanged behaviour).
- `ComposerProfileSelect.vue`: drops its own `mb-4` so the footer decides the spacing. Callers: the removed popover and
  drawer only.
- `Composer.vue`: renders the new picker instead of `ChatComposerSettingsPopover`; keeps `offeredGroups`,
  `effortChoices`, `effortLabel`, `onPickModel` and the action wiring.
- `scripts/check-fields.ts`: removes the `ComposerSettingsPopover.vue` entry of `ALLOWED` (its test asserts the entry is
  still needed, so it fails once the file is gone).
- `scripts/e2e/scenarios/chat-model-search.test.ts`: opens the picker without `#chat-model-popover` and finds models
  with the new `[data-testid="chat-model-row"][data-value…]` selectors (contract).
- `ModelSelection.vue`: one comment names the removed `ChatComposerSettingsPopover`; the comment is updated, no code.
- `package.json` and `.github/workflows/ci.yml`: one more `check:` script and step.
- `DESIGN.md`: rows for the new blocks and for `ShadcnPopover*` and `UiDrawerModal`.
- `de.json`, `en.json`: new keys, unused `settingsPopover` keys removed.

**New** (nothing existing can be extended to do it)

- `src/lib/models/types.ts`: the single `ModelGroup`/`ModelEntry` type (above).
- `src/lib/models/pickerOrder.ts`: the pure view function, the rail entries and the initial selection (FR-005). Candidates looked at: `filterModelGroups` (search only, no
  favorites, no limit, no shortcuts), `modelGroups` (grouping only). Neither ranks or limits.
- `src/lib/models/providerIcon.ts`: vendor to icon name (Lucide, or `haex-brand:` logo from `src/assets/brand-icons/`), letter fallback. No icon mapping for providers exists
  (a text search of `src/` for `providerIcon`, `vendorIcon` and `iconFor…` found none).
- `src/lib/models/favoritesStore.ts`: the favorites state machine without Vue or Tauri (`loaded` gate, write queue,
  rollback on failure), so the failure paths of FR-018 are checked by Node. Candidates: none (no list-valued
  preference helper exists).
- `src/composables/useModelFavorites.ts`: the favorites list over `usePreferences`, a thin wrapper around
  `favoritesStore.ts` that supplies the read, the write and the error toast. Candidates: `useFilesPrefs` (device
  scope, files-specific keys), `useReasoningPreference` (one model, one key). The state shape and the write queue are
  the same idea, so the structure follows `useFilesPrefs` without sharing code.
- `src/composables/useModelPicker.ts`: picker state (rail selection, query, expanded, keyboard focus) and the Ctrl+1..5
  handler over `pickerOrder`, shared by both shells.
- Components in `src/components/chat/`: `ModelPicker.vue` (trigger plus shell choice), `ModelPickerBody.vue`,
  `ModelPickerRail.vue`, `ModelPickerList.vue`, `ModelPickerReasoning.vue`. Each stays far below 500 lines; the split is
  by region so the body only wires them.
- `scripts/check-chat-model-picker.ts` and `scripts/e2e/scenarios/chat-model-picker.test.ts`.

**Removed**: `ComposerSettingsPopover.vue`, `ComposerSettingsDrawer.vue`, `ComposerEffortSelect.vue` (its states move into
`ModelPickerReasoning.vue`).

## UI Building Blocks

**Reused as it is**

- `UiDrawerModal`: compact shell (title, scroll area, footer slot). Not in `DESIGN.md` yet; the row is added.
- `ShadcnPopover`, `ShadcnPopoverTrigger`, `ShadcnPopoverContent`: regular shell, anchored to the composer trigger,
  outside click and Escape from Reka. Not in `DESIGN.md` yet; the row is added.
- `UiInput` (`type="search"`): the search field, as `DESIGN.md` §4 and the field check require. Keeps `data-testid="chat-model-search"`.
- `UiSelect`: the profile select in the footer, through `ComposerProfileSelect`.
- `Icon` (Lucide and the `haex-brand` logos) for provider icons, star, check, plus, chevron, close.
- Tokens only (`bg-popover`, `bg-hover`, `text-muted-foreground`, `border-border`, `ring-ring`); no literal colours.
- Feedback per `DESIGN.md` §6: error toast through `vue-sonner`, short empty-state text with the next action.

**Extended**

- `ComposerProfileSelect.vue` (`src/components/chat/`): loses its fixed bottom margin; no new variant.

**New** (each in `src/components/chat/`, the app's shared chat blocks; none inside a page)

| Block                                                   | Why nothing existing covers it                                                                                                                                                            | `DESIGN.md` line it adds                                                                                                                     |
| ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `ChatModelPicker` (`ModelPicker.vue`)                   | Trigger plus choice between popover and drawer; no existing control combines a model trigger with a panel.                                                                                | Component row: model picker for the composer, popover on a regular window, drawer on a compact one; disabled when no model is offered.       |
| `ChatModelPickerBody` (`ModelPickerBody.vue`)           | The two-column layout with rail, list, panel and footer exists nowhere else.                                                                                                              | Component row plus a layout note: rail, list and panel in one row; on a compact window chips, list, panel in a column.                       |
| `ChatModelPickerRail` (`ModelPickerRail.vue`)           | A provider filter rail (vertical icons, horizontal chips) is not a tab bar or a select. `ShadcnTabs` was considered and rejected: it has no icon-only vertical form with an action entry. | Component row: Favorites first, providers, settings entry; selected state shown by a bar or fill plus the accessible name, not colour alone. |
| `ChatModelPickerList` (`ModelPickerList.vue`)           | Rows with a star, a shortcut hint and "Show more" in a listbox. `ShadcnCommand` was considered and rejected: it brings its own filtering that would fight `filterModelGroups`.            | Component row: states chosen, focused, disabled, starred; shortcut hint on the first five rows of a regular window.                          |
| `ChatModelPickerReasoning` (`ModelPickerReasoning.vue`) | Replaces `ComposerEffortSelect`: a check-mark list instead of a select, keeping its four states (selectable, managed, unknown, hidden).                                                   | Component row: levels of the chosen model with a check mark; "Auto" first; states as text.                                                   |

`DESIGN.md` also gets the layout note under §5 (the picker is part of the Chat workspace's composer) and the two rows for
`ShadcnPopover*` and `UiDrawerModal`. Wrong-input, loading and empty states: the search without a match shows a short
text (existing key), the empty Favorites view shows how to star a model, a pending model load shows the panel empty and
the controls as today unavailable (spec FR-026).

## Project Structure

### Documentation (this feature)

```text
specs/120-model-picker-redesign/
├── spec.md
├── plan.md              # this file
├── research.md          # decisions R1–R8
├── data-model.md        # entities, the favorites record, the picker view
├── quickstart.md        # how to run and check it
├── contracts/
│   └── picker-contract.md   # props and events, test ids, keyboard map, preference record
├── checklists/requirements.md
└── tasks.md             # by /speckit-tasks, not by this command
```

### Source Code (repository root)

```text
src/
├── lib/models/
│   ├── types.ts                 # new: ModelGroup, ModelEntry (single definition)
│   ├── pickerOrder.ts           # new: pure view, rail entries, initial selection, shortcut mapping
│   ├── favoritesStore.ts        # new: pure favorites state (loaded gate, queue, rollback)
│   ├── providerIcon.ts          # new: vendor → icon name, letter fallback
│   └── search.ts                # types from ./types.ts
├── composables/
│   ├── useModelFavorites.ts     # new
│   ├── useModelPicker.ts        # new
│   └── useModelInventory.ts     # ModelGroup from lib, sets `vendor`
├── components/chat/
│   ├── ModelPicker.vue          # new (trigger + shell)
│   ├── ModelPickerBody.vue      # new
│   ├── ModelPickerRail.vue      # new
│   ├── ModelPickerList.vue      # new
│   ├── ModelPickerReasoning.vue # new
│   ├── ComposerProfileSelect.vue    # margin only
│   ├── Composer.vue             # renders ChatModelPicker
│   ├── ComposerSettingsPopover.vue  # removed
│   ├── ComposerSettingsDrawer.vue   # removed
│   └── ComposerEffortSelect.vue     # removed
└── i18n/locales/{de,en}.json

scripts/
├── check-chat-model-picker.ts   # new
├── check-fields.ts              # allowlist entry removed
└── e2e/scenarios/
    ├── chat-model-search.test.ts    # selectors adjusted
    └── chat-model-picker.test.ts    # new

DESIGN.md · package.json · .github/workflows/ci.yml
```

**Structure Decision**: frontend-only change inside the existing chat component folder and `lib/models`; the pure logic is
kept free of Vue and Tauri so Node can check it, as `lib/models/search.ts` and `lib/cli-tools.ts` already are.

## Complexity Tracking

No constitution violation to justify. Two deliberate deviations from the operator's first sketch, both simpler: one picker
body with two shells instead of `ModelPicker` plus `ModelPickerDrawer`, and `ShadcnPopover` instead of a hand-written
popover.
