# Contract: model picker (UI, keyboard, storage)

The feature exposes no network or Tauri interface. Its contracts are the component interface, the test ids and
keyboard map the e2e tests depend on, and the stored favorites record.

## Components (`src/components/chat/`)

`ChatModelPicker` (`ModelPicker.vue`), rendered by `Composer.vue` in place of `ChatComposerSettingsPopover`:

| Prop                                                         | Type                                | Meaning                                                             |
| ------------------------------------------------------------ | ----------------------------------- | ------------------------------------------------------------------- |
| `modelId`, `modelName`                                       | string                              | the displayed model (`displayModelId`, `displayModelName`)          |
| `modelGroups`                                                | `ModelGroup[]`                      | already profile-filtered (`offeredGroups`)                          |
| `effortChoices`, `effortLevel`, `effortLabel`, `effortState` | as today                            | the chat's effort state for the displayed model                     |
| `loadPending`                                                | boolean                             | `modelLoadPending`; the panel renders empty while true              |
| `disabled`, `modelDisabled`                                  | boolean                             | the model rows, stars and levels are locked; the picker still opens |
| `permissionMode`, `permissionDisabled`                       | `'manual'\|'auto'\|'plan'`, boolean | the approval mode shown in the footer switch (FR-028)               |

| Event                | Payload            | Emitted when                                                                                                                       |
| -------------------- | ------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| `update:modelId`     | model id           | a model is chosen (row click, Enter, Ctrl+N); `Composer.vue`'s `onPickModel` handles it, including the not-installed delegate case |
| `update:effortLevel` | level id or `null` | a level or "Auto" is clicked                                                                                                       |

Behaviour the parent relies on: the picker owns its open state; it closes on Ctrl+N, on Escape, on an outside click, on a
not-installed delegate pick and on a resize across the compact boundary; it does not close on a model row click, a star
click, a level click or a profile change.

`ModelPickerBody`, `ModelPickerRail`, `ModelPickerList`, `ModelPickerReasoning` are internal to the picker.

## Test ids and attributes

| Selector                                                                                                         | Element                                                                                                                     |
| ---------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `[data-testid="chat-settings-trigger"]`                                                                          | the trigger (unchanged; keeps its `title` and `aria-label` rules)                                                           |
| `[data-testid="chat-model-search"]`                                                                              | the search field (unchanged)                                                                                                |
| `[data-testid="chat-model-search-empty"]`                                                                        | no-match text (unchanged)                                                                                                   |
| `[data-testid="chat-model-picker"]`                                                                              | the popover or drawer content                                                                                               |
| `[data-testid="chat-model-rail-favorites"]`, `chat-model-rail-<providerId>`, `chat-model-rail-settings`          | rail entries; the selected one has `aria-current="true"`                                                                    |
| `[data-testid="chat-model-row"][data-value="<modelId>"]`                                                         | a model row button; `aria-pressed` is true on the chosen model; `data-shortcut="1"…"5"` on rows that carry one              |
| `[data-testid="chat-model-star"][data-value="<modelId>"]`                                                        | the star button; `aria-pressed` is true when starred; `disabled` until favorites have been read                             |
| `[data-testid="chat-model-show-more"]`                                                                           | the "Show more" button                                                                                                      |
| `[data-testid="chat-model-reasoning"]`                                                                           | the panel; `data-state` is `selectable`, `managed`, `unknown`, `none` (the vendor has no effort setting) or absent          |
| `[data-testid="chat-reasoning-option"][data-value="auto"\|"<levelId>"]`                                          | a level; `aria-checked` marks the effective one                                                                             |
| `[data-testid="chat-permission-mode-trigger"]`                                                                   | the footer button that shows the active mode and opens the popover                                                          |
| `[data-testid="chat-permission-mode"]`, `[data-testid="chat-permission-mode-<mode>"]` (`plan`, `manual`, `auto`) | the popover's radiogroup and its icon options; `aria-checked` marks the active one; a hover or focus previews the text only |
| `[data-testid="chat-permission-mode-description"]`                                                               | the description of the active or hovered approval mode; the popover keeps one height for all three texts                    |
| `[data-testid="chat-profile-select"]`                                                                            | the footer's profile select (unchanged, in `ComposerProfileSelect`)                                                         |

The old selectors `#chat-model-popover`, `#chat-profile-popover`, `#effort-level-popover`, `[role="option"]` on the model
list and `chat-settings-drawer` disappear; `scripts/e2e/scenarios/chat-model-search.test.ts` is the only consumer in the
repository.

## Keyboard

| Key                 | Context                                          | Effect                                                                                            |
| ------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------- |
| Enter / Space       | trigger                                          | opens the picker                                                                                  |
| typing              | picker open, regular window, focus in the picker | goes to the search field                                                                          |
| ArrowDown / ArrowUp | search field or a row                            | moves focus to the next or previous row button; from the search field ArrowDown enters the list   |
| Arrow keys          | a reasoning or approval-mode radio               | moves focus through that radio group; reasoning arrows also choose the focused level              |
| Enter               | a row                                            | chooses the model (stays open)                                                                    |
| Ctrl+1 … Ctrl+5     | open, regular window, empty query                | chooses the model of that visible row and closes; no row, no effect                               |
| Escape              | open                                             | closes, focus returns to the trigger                                                              |
| Tab                 | open                                             | cycles through rail, search, rows, stars, "Show more", levels, footer; every control is reachable |

## Stored record

See [data-model.md](../data-model.md): preference `chat.model.favorites`, scope vault, JSON array of model ids.

## Text (locale keys)

New keys under `chat.composer.modelPicker.*` in `de.json` and `en.json`: rail labels (favorites, settings), "Show more",
empty favorites hint, favorites load/save failure toast, shortcut hint label, reasoning panel title. Existing keys kept
(the panel's managed and unknown texts are `chat.effort.managed` and `.unknown`): `chat.composer.settingsButton`, `chat.model.choose`,
`chat.composer.settingsPopover.modelSearch.*`, `chat.composer.settingsPopover.profileLabel`, `chat.effort.*`.
Removed: `chat.composer.settingsPopover.title`, `.modelLabel`, `.effortLabel` if nothing else uses them (checked in tasks).
