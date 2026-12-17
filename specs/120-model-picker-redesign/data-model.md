# Data model: Model picker

No table, column or migration is added. One preference row is new; the rest is in-memory view data.

## Stored: favorites record

| Field      | Value                                                                                                             |
| ---------- | ----------------------------------------------------------------------------------------------------------------- |
| Table      | `preferences` (existing, CRDT-synced, ADR 0001)                                                                   |
| Scope      | `{ kind: 'vault' }` (device UUID = the vault sentinel)                                                            |
| Key        | `chat.model.favorites`                                                                                            |
| Value      | JSON array of model id strings, oldest star first, no duplicates. Example: `["local-qwen","3f2a…:claude-opus-5"]` |
| Absent row | no favorites                                                                                                      |

Rules:

- A model id is the id the picker lists (`ModelEntry.id`): a catalog id for the local model, `<providerUuid>:<remoteId>`
  for provider models.
- Starring appends the id; unstarring removes it. Starring an id already present changes nothing.
- A read that is not a JSON array of strings, or has duplicates, is normalised (non-strings dropped, first occurrence kept)
  and treated as the list; the next toggle writes it back normalised.
- An id that is not in the current model groups is kept in the stored list and skipped when the view is built (FR-017).
- Writes replace the whole value; the later of two concurrent writes wins (FR-019).
- No toggle is accepted before a read has succeeded (pending or failed read): the in-memory list would be empty or
  partial and the whole-value write would replace the stored list (FR-018).
- A placeholder id (`delegate-<vendor>:not-installed`, `:not-connected`) and a disabled entry are never starrable, so
  they never enter the list through the picker.

Unchanged and related: `chat.reasoning_option.<modelId>` (vault scope, one row per model, absent = Auto) keeps the level
the panel checks and sets.

## In memory

### ModelGroup / ModelEntry (`lib/models/types.ts`)

```text
ModelGroup { providerId: string, providerName: string, vendor?: string, models: ModelEntry[] }
ModelEntry { id: string, name: string, disabled?: boolean }
```

`vendor`: `'local'` for the local group, the delegate adapter (`claude`, `codex`, `abacusai`) for delegate groups,
unset for `api_key` providers. Replaces three copies of the type.

### PickerSelection

`{ kind: 'favorites' } | { kind: 'provider', providerId } | { kind: 'search', query }`. The rail sets the first two; a
non-empty query overrides them (`search`) and clearing it returns to the rail's selection (spec edge case).
Initial value on open: the provider of the model in use, else the first provider (FR-005).

### PickerRow (output of `pickerView`)

```text
PickerRow {
  model: ModelEntry
  provider: { id, name, vendor? }
  favorite: boolean        // in the favorites list
  starrable: boolean       // false for placeholder and disabled entries
  shortcut: 1|2|3|4|5|null
  showProvider: boolean    // Favorites view and search results
  chosen: boolean          // id === displayModelId
}
PickerView { rows: PickerRow[], hasMore: boolean, emptyReason: 'no-match' | 'no-favorites' | null }
```

### Rail entries

`[ favorites, ...providers with at least one offered model, settings ]`. The settings entry is an action, not a
selection (it opens `/ai/providers`). A provider whose models the profile all excludes has no entry.

### State of the open picker (`useModelPicker`)

`selection`, `query`, `expanded`, `focusedRowId`. All reset on every open (query empty, `expanded` false); `selection` is
recomputed per FR-005. Nothing of this is persisted.

## State transitions

- Click model row: `chat.model.select` (existing). The picker stays open; `chosen` follows `displayModelId`; the panel
  follows the displayed model's effort state and is empty while `modelLoadPending`.
- Ctrl+N: the same pick, then close.
- Star: favorites list changes in memory, write queued; on failure the list is restored and a toast shows.
- Level click: `chat.reasoning.set` (existing); the panel check follows `effortLevel`.
- Profile change in the footer: `unavailableModelIds` changes, groups are re-derived, `pickerView` recomputes; the
  displayed model is not changed by the picker.
- Another device changes favorites: `preferences` change event, re-read, rows update.
