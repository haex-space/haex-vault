# Research: Model picker dialog

Each entry: decision, reason, alternatives rejected. Facts were read from the code on 2026-12-16 (paths in
[plan.md](./plan.md), section Reuse).

## R1. One body in two shells, `ShadcnPopover` instead of a hand-written popover

**Decision.** `ModelPickerBody` holds rail, list, panel and footer. `ModelPicker` puts it into `ShadcnPopover*` when the
window is not compact and into `UiDrawerModal` when `wm.compact`. The body takes a `compact` prop that only switches the
rail between a vertical icon column and a chip row, and the panel between the right column and a section below the list.

**Why.** The old popover is 392 lines, of which most are positioning (`positionPopover`, resize and scroll listeners),
outside-click and Escape handling and a workaround for Reka Select content teleported outside the panel
(`isInsideRekaPopperContent`). `ShadcnPopover` (Reka `Popover`) provides anchoring, outside click, Escape and focus return.
The old drawer duplicated the model list markup; one body removes that copy.

**Rejected.** Two separate components with duplicated markup (the operator's first sketch): twice the markup for the same
rows. A hand-written popover again: re-implements Reka. `ShadcnDialog` for the regular window: centred modal, loses the
anchoring to the composer that the trigger has today.

**Risk and check.** The footer's `UiSelect` opens its own Reka layer inside the popover. Reka's dismissable layers handle
nesting, so a click in the select list must not close the popover; the e2e scenario covers it. If it does close,
the fallback is the existing guard on `[data-reka-popper-content-wrapper]` in `@interact-outside`.

## R2. Ordering, limit and shortcuts as one pure function

**Decision.** `pickerView(input)` in `lib/models/pickerOrder.ts`:

- input: `groups` (already profile-filtered), `favorites` (ordered ids), a selection (`favorites` | `provider` + id |
  `search` + query), `expanded`;
- output: ordered `rows` (model, provider, `favorite`, `starrable`, `shortcut` 1–5 or null, `showProvider`), `hasMore`,
  `emptyReason` (`no-match` | `no-favorites` | null).

Rules, each from the spec: favorites first in star order then the groups' own order (FR-008); placeholder and disabled
entries after the real models of their provider, no star, no shortcut, not counted (FR-006a); five rows unless `expanded`
or searching or in the Favorites view (FR-007, FR-008); shortcuts only on the first five counted rows when the query is
empty (FR-006, FR-020); `showProvider` in the Favorites view and in search results (FR-009a); favorites not present in
`groups` are skipped, never reported as errors (FR-017). `shortcutTarget(rows, n)` returns the model id or `null`.

**Why.** Everything the user sees that is not styling is in this function, so a Node check
(`scripts/check-chat-model-picker.ts`) covers it without a browser, as spec 031 did for search. Search itself stays
`filterModelGroups`; the function calls it, it does not copy it.

**Rejected.** Ordering inside the components (untestable without a browser). Sorting favorites by name (spec says star order).

## R3. Favorites: one vault preference holding a JSON list

**Decision.** Key `chat.model.favorites`, scope `{ kind: 'vault' }`, value a JSON array of model ids. Read once when the
picker is first needed, re-read on `onVaultTablesChanged(['preferences'])` so a star set on another device shows without
reopening anything. A toggle updates the list in memory at once, writes the whole list through a per-composable promise
queue (writes in call order, as `useReasoningPreference` does per model), and on failure restores the previous list and
shows `toast.error`. The state machine is the pure `lib/models/favoritesStore.ts` (the composable only supplies read,
write and toast), so Node checks it. A toggle is refused until a read has succeeded: after a failed or pending read the
in-memory list is empty, and writing it would replace the vault's stored favorites.

**Why.** The backend already stores vault-scope rows and CRDT-syncs them (ADR 0001); the key passes `validate_key` (it
contains a dot); no Rust or migration change. The JSON value has no length limit in `validate_value` for this key.
Parsing is defensive: invalid JSON, a non-array or non-string items give an empty list for that read, and the next
successful toggle rewrites it.

**Known limit (spec FR-019).** Two devices that star at the same moment: the later write replaces the earlier list. The
alternative, one preference row per favorite with a counter or timestamp as value, merges concurrent stars but needs
ordering logic over rows and many keys for a list of a handful of entries. Rejected for now; revisit if lost stars are
ever reported.

**Rejected.** Device scope (the operator chose vault-wide). A new table (not needed). Local storage (not synced, bypasses
the CRDT path).

## R4. Icons: Lucide, plus the logos that exist

**Decision.** `providerIcon(vendor, providerName)` returns `{ icon }` for `local` and the delegate adapters (`claude`,
`codex`, `abacusai`), else `{ letter }` from the provider name. Names are Lucide for local (`lucide:cpu`), Favorites
(`lucide:star`) and the settings entry (`lucide:plus`), and the vendors' logos
for Claude (the mark in its brand colour) and Codex (the OpenAI mark in the text colour): SVGs in `src/assets/brand-icons/` (a Nuxt Icon custom collection `haex-brand`,
from theSVG, MIT, see its NOTICE). All names are literals in a `.ts` file, which the Nuxt icon bundle scan reads
(`globInclude: ['**/*.{vue,ts}']`, `includeCustomCollections`), so the app stays offline-safe.

**Why.** `@iconify-json/lucide` is the only set installed, so generic icons come from there. The first version used
generic Lucide icons for the three delegates too; on review the operator wanted the real logos. They are two SVG files
from the MIT-licensed theSVG catalogue (already the source of a bundled icon set), no new dependency, kept in a custom
collection. They are the vendors' marks, used only to show which tool a model belongs to. Abacus.AI is in neither
theSVG nor LobeHub icons and publishes no vector mark; `abacusai.svg` wraps the 192 px favicon of abacus.ai as an `<image>`
(a raster image with its own dark tile) until a vector logo exists.

**Where `vendor` comes from.** `ModelGroup` has no vendor today. `useModelInventory` builds the groups from providers
(`adapter` for delegates, `kind` for the rest): it sets `vendor: 'local'` for the local group and `vendor: p.adapter` for
delegate groups (connected and not), and leaves it unset for `api_key` providers.

**Rejected.** Deriving the vendor from the provider's name (breaks when the user renames a provider). Brand icon set.

## R5. Ctrl+1..5

**Decision.** While the popover is open on a regular window, a `keydown` handler on the popover content (not on
`document`, so nothing leaks when closed) accepts `key` `1`–`5` with `ctrlKey` and no `altKey`, `metaKey`, `shiftKey`
while the query is empty; it calls `shortcutTarget`, then the same pick path as a click, then closes the popover, and
calls `preventDefault`. Anything else passes through.

**Why.** The Tauri webview has no browser tabs, so a browser's Ctrl+digit tab switch does not apply. Whether a given desktop or
window manager reserves the chord is not known here; the spec accepts that (edge cases), and the click path always works.
The e2e scenario presses Ctrl+3 on the platforms the harness runs.

**Rejected.** A global shortcut (works while the picker is closed, which FR-020 forbids). Showing `Cmd` on macOS (the spec
fixes Ctrl everywhere).

## R6. The reasoning panel uses the chat's existing effort state

**Finding.** `useReasoningPreference` keeps the effective level for the displayed model only, remembered per model in
`chat.reasoning_option.<modelId>`, and `Composer.vue` already derives `effortChoices`, `effortLabel`, `effortState`.
After the clarification (no preview) the panel shows exactly the displayed model, so it can take these as props
unchanged and call `chat.reasoning.set` for a click.

**Timing.** `chat.model.select` loads the model; `displayModelId` and the capability record follow. Between the click and
the new capabilities the state can be `hidden` or `unknown` for a moment. The panel therefore renders nothing while
`modelLoadPending` is true and shows the state text only afterwards, so there is no flash of a wrong list.

**Rejected.** A per-model read of the preference for any highlighted model (needed only for the dropped preview).

## R7. Focus, touch and closing

**Decision.** `ShadcnPopoverContent` `@open-auto-focus`: prevent Reka's default and focus the `UiInput` (`focus()` is
exposed) unless `matchMedia('(pointer: coarse)')` (as `hasTouchScreen` today). The drawer never takes the focus by
itself (FR-024). Escape and outside click close through Reka and return focus to the trigger. Arrow keys move focus
between row buttons (a small handler in `useModelPicker`, no roving-tabindex library). A model click does not close;
Ctrl+N, a not-installed delegate and a resize across the compact boundary do (the shell watches `wm.compact`).

**Why simpler than before.** The old code fought Reka Select's type-ahead and focus reclaiming (`reclaimSearchFocus`,
`onModelListFocusin`, `onModelListKeydownCapture`). The search field is now an ordinary input outside any Select, so
none of that is needed.

## R8. Tests

- **Node check** `scripts/check-chat-model-picker.ts`: order, five-row limit, expanded, Favorites view without limit,
  provider filter, search with provider labels, placeholder and disabled entries, unknown favorites skipped,
  shortcut mapping, empty reasons. Loaded with Node type stripping like `check-chat-model-search.ts`.
- **Favorites parsing** (invalid JSON, wrong types, duplicates) tested in the same script through a pure `parseFavorites`
  exported from `lib/models/pickerOrder.ts`, so the composable stays thin. The favorites state machine
  (`lib/models/favoritesStore.ts`: toggle refused before a successful read, whole-list write, rollback and one error
  callback on a failed write, writes in call order) is tested there too; this is where FR-018 and SC-006 are verified. The
  error toast itself is the manual step 7 of the quickstart.
- **E2E** `chat-model-picker.test.ts` (new): click choose keeps the picker open and shows levels; level click sets the
  effort; Ctrl+3 chooses and closes; star toggles without choosing and survives reopening; Favorites view; profile
  change inside the picker keeps it open. `chat-model-search.test.ts` keeps its search and keyboard assertions with new
  selectors.
- **Existing checks** that must keep passing: `check:chat-model-search`, `check:fields` (one allowlist entry removed),
  `check:design`, `check:settings` (loads components through the script-setup sandbox; no picker component is loaded there).
- **Multi-device favorites (SC-004)**: a two-device e2e scenario in the manner of `sync-two-devices.test.ts`
  (`ctx.group({ users: { anna: ['laptop', 'phone'] } })`): a star set on one device shows on the other.
