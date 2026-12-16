// What the composer's model picker lists, in which order, and which rows carry a shortcut (spec 120,
// research R2). Pure: no Vue or Tauri import, so `scripts/check-chat-model-picker.ts` runs it without a
// browser. Search itself stays `filterModelGroups` (spec 031); this module only calls it.
import { isNotInstalledEntry } from '../cli-tools.ts'
import { filterModelGroups } from './search.ts'
import type { ModelEntry, ModelGroup } from './types.ts'

/** Rows shown before "Show more", and the number of Ctrl+N shortcuts. */
export const VISIBLE_ROWS = 5

/**
 * Delegate vendors whose models have no reasoning setting at all (their adapter reports none and
 * the program offers none), so the reasoning panel says that instead of "not known yet".
 */
const VENDORS_WITHOUT_EFFORT: readonly string[] = ['abacusai']

export function hasNoEffortSetting(vendor: string | undefined): boolean {
  return vendor !== undefined && VENDORS_WITHOUT_EFFORT.includes(vendor)
}

/** What the rail selects: the starred models, or one provider. */
export type RailSelection =
  { kind: 'favorites' } | { kind: 'provider'; providerId: string }

/** The rail's selection, or a search over every provider while the query is not empty. */
export type PickerSelection = RailSelection | { kind: 'search'; query: string }

export type RailEntry =
  | { kind: 'favorites' }
  | {
      kind: 'provider'
      providerId: string
      providerName: string
      vendor?: string
    }
  | { kind: 'settings' }

export type PickerRow = {
  model: ModelEntry
  provider: { id: string; name: string; vendor?: string }
  /** The model is in the favorites list. */
  favorite: boolean
  /** A star may be shown: false for placeholder and disabled entries. */
  starrable: boolean
  shortcut: 1 | 2 | 3 | 4 | 5 | null
  /** The provider name is shown beside the model name (Favorites view and search results). */
  showProvider: boolean
  chosen: boolean
}

export type PickerView = {
  rows: PickerRow[]
  hasMore: boolean
  emptyReason: 'no-match' | 'no-favorites' | null
}

export type PickerViewInput = {
  /** Already limited to the models the active profile offers. */
  groups: readonly ModelGroup[]
  /** Starred model ids, oldest star first. */
  favorites: readonly string[]
  /** The ids the Favorites view keeps listing (a row unstarred since the picker opened stays until it closes). */
  viewFavorites?: readonly string[]
  selection: PickerSelection
  expanded: boolean
  chosenId: string
}

const NOT_CONNECTED = /^delegate-[a-z0-9]+:not-connected$/

/** A delegate entry that is no model: its tool is not installed or it is not connected. */
function isPlaceholder(modelId: string): boolean {
  return isNotInstalledEntry(modelId) || NOT_CONNECTED.test(modelId)
}

/** Only a real, selectable model can be starred (data-model: placeholder and disabled entries never are). */
export function isStarrable(entry: ModelEntry): boolean {
  return !entry.disabled && !isPlaceholder(entry.id)
}

type Candidate = { group: ModelGroup; model: ModelEntry }

function candidatesOf(groups: readonly ModelGroup[]): Candidate[] {
  return groups.flatMap((group) =>
    group.models.map((model) => ({ group, model })),
  )
}

/** Favorites first in star order, then the other real models, then the entries that are no model. */
function ordered(
  candidates: Candidate[],
  favorites: readonly string[],
): { counted: Candidate[]; uncounted: Candidate[] } {
  const rank = new Map(favorites.map((id, index) => [id, index]))
  const real = candidates.filter((c) => isStarrable(c.model))
  const starred = real
    .filter((c) => rank.has(c.model.id))
    .sort((a, b) => rank.get(a.model.id)! - rank.get(b.model.id)!)
  const others = real.filter((c) => !rank.has(c.model.id))
  return {
    counted: [...starred, ...others],
    uncounted: candidates.filter((c) => !isStarrable(c.model)),
  }
}

/** The ordered, limited rows of the picker for one selection (research R2, spec FR-006 to FR-009a). */
export function pickerView(input: PickerViewInput): PickerView {
  const { selection, favorites, chosenId } = input
  const favoriteIds = new Set(favorites)
  const searching = selection.kind === 'search'
  const inFavorites = selection.kind === 'favorites'

  let counted: Candidate[]
  let uncounted: Candidate[] = []
  if (selection.kind === 'favorites') {
    const byId = new Map(
      candidatesOf(input.groups).map((c) => [c.model.id, c] as const),
    )
    counted = (input.viewFavorites ?? favorites)
      .map((id) => byId.get(id))
      .filter((c): c is Candidate => c !== undefined && isStarrable(c.model))
  } else {
    const groups =
      selection.kind === 'provider'
        ? input.groups.filter((g) => g.providerId === selection.providerId)
        : filterModelGroups(input.groups, selection.query)
    ;({ counted, uncounted } = ordered(candidatesOf(groups), favorites))
  }

  // Only a list of one provider is limited; the Favorites view and a search list everything.
  const limited = selection.kind === 'provider' && !input.expanded
  const hasMore = limited && counted.length > VISIBLE_ROWS
  const visible = hasMore
    ? counted.slice(0, VISIBLE_ROWS)
    : [...counted, ...uncounted]

  const rows = visible.map(({ group, model }, index): PickerRow => {
    const starrable = isStarrable(model)
    const shortcut = !searching && starrable && index < VISIBLE_ROWS
    return {
      model,
      provider: {
        id: group.providerId,
        name: group.providerName,
        ...(group.vendor === undefined ? {} : { vendor: group.vendor }),
      },
      favorite: starrable && favoriteIds.has(model.id),
      starrable,
      shortcut: shortcut ? ((index + 1) as PickerRow['shortcut']) : null,
      showProvider: searching || inFavorites,
      chosen: model.id === chosenId,
    }
  })

  let emptyReason: PickerView['emptyReason'] = null
  if (rows.length === 0) {
    if (inFavorites) emptyReason = 'no-favorites'
    else if (searching) emptyReason = 'no-match'
  }
  return { rows, hasMore, emptyReason }
}

/** The rail: Favorites, every provider with at least one offered model, then the settings entry. */
export function railEntries(groups: readonly ModelGroup[]): RailEntry[] {
  return [
    { kind: 'favorites' },
    ...groups
      .filter((group) => group.models.length > 0)
      .map((group): RailEntry => ({
        kind: 'provider',
        providerId: group.providerId,
        providerName: group.providerName,
        ...(group.vendor === undefined ? {} : { vendor: group.vendor }),
      })),
    { kind: 'settings' },
  ]
}

/** On every open: the provider of the model in use, else the first provider (FR-005). */
export function initialSelection(
  groups: readonly ModelGroup[],
  chosenId: string,
): RailSelection {
  const withModels = groups.filter((group) => group.models.length > 0)
  const own = withModels.find((group) =>
    group.models.some((model) => model.id === chosenId),
  )
  const group = own ?? withModels[0]
  return group === undefined
    ? { kind: 'favorites' }
    : { kind: 'provider', providerId: group.providerId }
}

/** A non-empty query searches everything; clearing it returns to the rail's selection (FR-010). */
export function effectiveSelection(
  rail: RailSelection,
  query: string,
): PickerSelection {
  return query.trim() === '' ? rail : { kind: 'search', query }
}

/** The model id behind Ctrl+`n`, or `null` when no visible row carries it. */
export function shortcutTarget(
  rows: readonly PickerRow[],
  n: number,
): string | null {
  return rows.find((row) => row.shortcut === n)?.model.id ?? null
}

/** The stored favorites value as a list: invalid JSON or a non-array is empty, non-strings are dropped, the first of a duplicate stays. */
export function parseFavorites(raw: string | null): string[] {
  if (raw === null || raw === '') return []
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return []
  }
  if (!Array.isArray(parsed)) return []
  return [
    ...new Set(
      parsed.filter((item): item is string => typeof item === 'string'),
    ),
  ]
}
