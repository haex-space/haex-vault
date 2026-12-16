// `pnpm check:chat-model-picker` (spec 120): the model picker's pure logic. What the list shows, in
// which order, which rows carry a shortcut, the rail, the initial selection, the favorites parsing
// and the favorites state machine. Loaded with Node type stripping like check-chat-model-search.ts.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { createFavoritesStore } from '../src/lib/models/favoritesStore.ts'
import {
  effectiveSelection,
  hasNoEffortSetting,
  initialSelection,
  isStarrable,
  parseFavorites,
  pickerView,
  railEntries,
  shortcutTarget,
  type PickerRow,
  type PickerSelection,
} from '../src/lib/models/pickerOrder.ts'
import type { ModelGroup } from '../src/lib/models/types.ts'

function group(
  providerId: string,
  count: number,
  extra: Partial<ModelGroup> = {},
): ModelGroup {
  return {
    providerId,
    providerName: providerId.toUpperCase(),
    models: Array.from({ length: count }, (_, i) => ({
      id: `${providerId}:m${i + 1}`,
      name: `${providerId} model ${i + 1}`,
    })),
    ...extra,
  }
}

const ALPHA = group('alpha', 7)
const BETA = group('beta', 3)
const NOT_INSTALLED: ModelGroup = {
  providerId: 'delegate-codex',
  providerName: 'Codex',
  vendor: 'codex',
  models: [{ id: 'delegate-codex:not-installed', name: 'Not installed' }],
}
const NOT_CONNECTED: ModelGroup = {
  providerId: 'delegate-abacusai',
  providerName: 'Abacus',
  vendor: 'abacusai',
  models: [
    {
      id: 'delegate-abacusai:not-connected',
      name: 'Not connected',
      disabled: true,
    },
  ],
}
const GROUPS = [ALPHA, BETA]

const PROVIDER_ALPHA: PickerSelection = {
  kind: 'provider',
  providerId: 'alpha',
}
const PROVIDER_BETA: PickerSelection = { kind: 'provider', providerId: 'beta' }
const FAVORITES_VIEW: PickerSelection = { kind: 'favorites' }

function view(input: {
  groups?: ModelGroup[]
  favorites?: string[]
  viewFavorites?: string[]
  selection?: PickerSelection
  expanded?: boolean
  chosenId?: string
}) {
  return pickerView({
    groups: input.groups ?? GROUPS,
    favorites: input.favorites ?? [],
    viewFavorites: input.viewFavorites,
    selection: input.selection ?? PROVIDER_ALPHA,
    expanded: input.expanded ?? false,
    chosenId: input.chosenId ?? '',
  })
}

const ids = (rows: PickerRow[]) => rows.map((row) => row.model.id)

test('a provider view shows the first five rows and reports more', () => {
  const result = view({})
  assert.deepEqual(ids(result.rows), [
    'alpha:m1',
    'alpha:m2',
    'alpha:m3',
    'alpha:m4',
    'alpha:m5',
  ])
  assert.equal(result.hasMore, true)
  assert.equal(result.emptyReason, null)
})

test('a provider with five rows or fewer has no "Show more"', () => {
  const result = view({ selection: PROVIDER_BETA })
  assert.deepEqual(ids(result.rows), ['beta:m1', 'beta:m2', 'beta:m3'])
  assert.equal(result.hasMore, false)
})

test('expanded shows every row of the provider', () => {
  const result = view({ expanded: true })
  assert.equal(result.rows.length, 7)
  assert.equal(result.hasMore, false)
})

test('favorites come first in star order, then the provider order', () => {
  const result = view({
    favorites: ['alpha:m4', 'beta:m1', 'alpha:m2'],
    expanded: true,
  })
  assert.deepEqual(ids(result.rows).slice(0, 3), [
    'alpha:m4',
    'alpha:m2',
    'alpha:m1',
  ])
  assert.equal(result.rows[0]!.favorite, true)
  assert.equal(result.rows[1]!.favorite, true)
  assert.equal(result.rows[2]!.favorite, false)
})

test('a favorite beyond the fifth position moves into the five visible rows', () => {
  const result = view({ favorites: ['alpha:m7'] })
  assert.equal(result.rows[0]!.model.id, 'alpha:m7')
  assert.equal(result.rows.length, 5)
})

test('selecting a provider narrows the list to it', () => {
  const result = view({ selection: PROVIDER_BETA, expanded: true })
  assert.ok(result.rows.every((row) => row.provider.id === 'beta'))
})

test('the Favorites view lists every starred model, with no limit', () => {
  const favorites = [
    'alpha:m6',
    'beta:m2',
    'alpha:m1',
    'alpha:m2',
    'alpha:m3',
    'alpha:m4',
    'alpha:m5',
  ]
  const result = view({ selection: FAVORITES_VIEW, favorites })
  assert.deepEqual(ids(result.rows), favorites)
  assert.equal(result.hasMore, false)
  assert.equal(result.emptyReason, null)
})

test('a search lists every match across providers with the provider name and no shortcuts', () => {
  const result = view({ selection: { kind: 'search', query: 'model' } })
  assert.equal(result.rows.length, 10)
  assert.equal(result.hasMore, false)
  assert.ok(result.rows.every((row) => row.showProvider))
  assert.ok(result.rows.every((row) => row.shortcut === null))
  assert.ok(new Set(result.rows.map((row) => row.provider.id)).size > 1)
})

test('showProvider is set only in the Favorites view and in a search', () => {
  assert.ok(view({}).rows.every((row) => !row.showProvider))
  const favorites = view({ selection: FAVORITES_VIEW, favorites: ['beta:m1'] })
  assert.ok(favorites.rows.every((row) => row.showProvider))
})

test('shortcuts 1 to 5 sit on the first five rows while the query is empty', () => {
  const result = view({ expanded: true })
  assert.deepEqual(
    result.rows.map((row) => row.shortcut),
    [1, 2, 3, 4, 5, null, null],
  )
})

test('the Favorites view gives the first five rows a shortcut, the rest none', () => {
  const favorites = [
    'alpha:m1',
    'alpha:m2',
    'alpha:m3',
    'beta:m1',
    'beta:m2',
    'beta:m3',
  ]
  const result = view({ selection: FAVORITES_VIEW, favorites })
  assert.deepEqual(
    result.rows.map((row) => row.shortcut),
    [1, 2, 3, 4, 5, null],
  )
})

test('placeholder and disabled entries follow the real models, with no star, no shortcut and no count', () => {
  const result = view({
    groups: [NOT_INSTALLED, NOT_CONNECTED, BETA],
    selection: { kind: 'search', query: '' },
  })
  // A search with an empty query is the whole list.
  assert.equal(result.rows.length, 5)
  const real = result.rows.filter((row) => row.starrable)
  const rest = result.rows.filter((row) => !row.starrable)
  assert.deepEqual(ids(result.rows), [...ids(real), ...ids(rest)])
  assert.deepEqual(ids(rest), [
    'delegate-codex:not-installed',
    'delegate-abacusai:not-connected',
  ])
  assert.ok(rest.every((row) => row.shortcut === null && !row.favorite))
})

test('placeholders do not count toward the five rows', () => {
  const mixed: ModelGroup = {
    providerId: 'mixed',
    providerName: 'Mixed',
    models: [
      { id: 'mixed:a', name: 'A' },
      { id: 'mixed:b', name: 'B' },
      { id: 'mixed:off', name: 'Off', disabled: true },
      { id: 'mixed:c', name: 'C' },
    ],
  }
  const result = view({
    groups: [mixed],
    selection: { kind: 'provider', providerId: 'mixed' },
  })
  assert.deepEqual(ids(result.rows), [
    'mixed:a',
    'mixed:b',
    'mixed:c',
    'mixed:off',
  ])
  assert.deepEqual(
    result.rows.map((row) => row.shortcut),
    [1, 2, 3, null],
  )
  assert.equal(result.hasMore, false)
})

test('a placeholder cannot be starred, even when its id is stored as a favorite', () => {
  assert.equal(
    isStarrable({ id: 'delegate-codex:not-installed', name: 'x' }),
    false,
  )
  assert.equal(
    isStarrable({ id: 'delegate-x:not-connected', name: 'x' }),
    false,
  )
  assert.equal(isStarrable({ id: 'p:m', name: 'x', disabled: true }), false)
  assert.equal(isStarrable({ id: 'p:m', name: 'x' }), true)
  const result = view({
    groups: [NOT_INSTALLED],
    selection: { kind: 'provider', providerId: 'delegate-codex' },
    favorites: ['delegate-codex:not-installed'],
  })
  assert.equal(result.rows[0]!.favorite, false)
  assert.equal(result.rows[0]!.starrable, false)
  const inFavorites = view({
    groups: [NOT_INSTALLED],
    selection: FAVORITES_VIEW,
    favorites: ['delegate-codex:not-installed'],
  })
  assert.equal(inFavorites.rows.length, 0)
})

test('favorites that are not in the groups are skipped without error', () => {
  const result = view({
    selection: FAVORITES_VIEW,
    favorites: ['gone:x', 'alpha:m1', 'gone:y'],
  })
  assert.deepEqual(ids(result.rows), ['alpha:m1'])
})

test('viewFavorites keeps an unstarred row in the Favorites view, shown unstarred', () => {
  const result = view({
    selection: FAVORITES_VIEW,
    favorites: ['alpha:m2'],
    viewFavorites: ['alpha:m1', 'alpha:m2'],
  })
  assert.deepEqual(ids(result.rows), ['alpha:m1', 'alpha:m2'])
  assert.deepEqual(
    result.rows.map((row) => row.favorite),
    [false, true],
  )
})

test('emptyReason tells an empty Favorites view from a search without a match', () => {
  assert.equal(view({ selection: FAVORITES_VIEW }).emptyReason, 'no-favorites')
  assert.equal(
    view({ selection: FAVORITES_VIEW, favorites: ['gone:x'] }).emptyReason,
    'no-favorites',
  )
  const search = view({ selection: { kind: 'search', query: 'zzzzzzzz' } })
  assert.equal(search.rows.length, 0)
  assert.equal(search.emptyReason, 'no-match')
})

test('chosen follows the model id', () => {
  const result = view({ chosenId: 'alpha:m2' })
  assert.deepEqual(
    result.rows.map((row) => row.chosen),
    [false, true, false, false, false],
  )
})

test('shortcutTarget returns the model id of that row, else null', () => {
  const rows = view({ expanded: true }).rows
  assert.equal(shortcutTarget(rows, 3), 'alpha:m3')
  assert.equal(shortcutTarget(rows, 5), 'alpha:m5')
  assert.equal(shortcutTarget(rows, 6), null)
  assert.equal(shortcutTarget(view({ selection: PROVIDER_BETA }).rows, 4), null)
})

test('parseFavorites accepts a list of strings and repairs anything else', () => {
  assert.deepEqual(parseFavorites('["a","b"]'), ['a', 'b'])
  assert.deepEqual(parseFavorites(null), [])
  assert.deepEqual(parseFavorites(''), [])
  assert.deepEqual(parseFavorites('not json'), [])
  assert.deepEqual(parseFavorites('{"a":1}'), [])
  assert.deepEqual(parseFavorites('"a"'), [])
  assert.deepEqual(parseFavorites('["a",1,null,"b",{}]'), ['a', 'b'])
  assert.deepEqual(parseFavorites('["a","b","a","c","b"]'), ['a', 'b', 'c'])
})

test('railEntries lists Favorites, the providers with models, then settings', () => {
  const empty: ModelGroup = {
    providerId: 'empty',
    providerName: 'Empty',
    models: [],
  }
  const entries = railEntries([ALPHA, empty, NOT_INSTALLED])
  assert.deepEqual(
    entries.map((entry) => entry.kind),
    ['favorites', 'provider', 'provider', 'settings'],
  )
  const providers = entries.filter((entry) => entry.kind === 'provider')
  assert.deepEqual(
    providers.map((entry) => entry.providerId),
    ['alpha', 'delegate-codex'],
  )
  assert.equal(providers[1]!.vendor, 'codex')
})

test('initialSelection picks the provider of the chosen model, else the first provider', () => {
  assert.deepEqual(initialSelection(GROUPS, 'beta:m2'), PROVIDER_BETA)
  assert.deepEqual(initialSelection(GROUPS, ''), PROVIDER_ALPHA)
  assert.deepEqual(initialSelection(GROUPS, 'gone:x'), PROVIDER_ALPHA)
  assert.deepEqual(initialSelection([], ''), FAVORITES_VIEW)
})

test('a non-empty query overrides the rail selection and clearing it returns to it', () => {
  assert.deepEqual(effectiveSelection(PROVIDER_BETA, 'abc'), {
    kind: 'search',
    query: 'abc',
  })
  assert.deepEqual(effectiveSelection(PROVIDER_BETA, '   '), PROVIDER_BETA)
  assert.deepEqual(effectiveSelection(PROVIDER_BETA, ''), PROVIDER_BETA)
  assert.deepEqual(effectiveSelection(FAVORITES_VIEW, ''), FAVORITES_VIEW)
})

// The favorites state machine (FR-015 to FR-019).
function storeWith(options: {
  stored?: string[]
  failRead?: boolean
  failWrite?: boolean
}) {
  const writes: string[][] = []
  const changes: string[][] = []
  const errors: number[] = []
  const gates: Array<() => void> = []
  const store = createFavoritesStore({
    read: async () => {
      if (options.failRead) throw new Error('read')
      return options.stored ?? []
    },
    write: async (list) => {
      await new Promise<void>((resolve) => gates.push(resolve))
      if (options.failWrite) throw new Error('write')
      writes.push([...list])
    },
    onChange: (list) => changes.push([...list]),
    onError: () => errors.push(1),
  })
  const release = async () => {
    // Let the queued write start, then let it finish.
    await new Promise((resolve) => setTimeout(resolve, 0))
    gates.shift()?.()
  }
  return { store, writes, changes, errors, release }
}

test('a toggle before a successful load is refused and writes nothing', async () => {
  const { store, writes, errors } = storeWith({ stored: ['a'] })
  assert.equal(store.loaded, false)
  assert.equal(await store.toggle('b'), false)
  assert.deepEqual(writes, [])
  assert.deepEqual(store.list, [])
  assert.equal(errors.length, 0)
})

test('after a failed load a toggle is refused and the failure was reported once', async () => {
  const { store, writes, errors } = storeWith({ failRead: true })
  await store.load()
  assert.equal(store.loaded, false)
  assert.equal(await store.toggle('b'), false)
  assert.deepEqual(writes, [])
  assert.equal(errors.length, 1)
})

test('after a successful load a toggle appends or removes and writes the whole list', async () => {
  const { store, writes, release } = storeWith({ stored: ['a'] })
  await store.load()
  assert.equal(store.loaded, true)
  const added = store.toggle('b')
  assert.deepEqual(store.list, ['a', 'b'])
  await release()
  assert.equal(await added, true)
  const removed = store.toggle('a')
  assert.deepEqual(store.list, ['b'])
  await release()
  await removed
  assert.deepEqual(writes, [['a', 'b'], ['b']])
})

test('a failed write restores the list as it was and reports once', async () => {
  const { store, changes, errors, release } = storeWith({
    stored: ['a'],
    failWrite: true,
  })
  await store.load()
  const result = store.toggle('b')
  assert.deepEqual(store.list, ['a', 'b'])
  await release()
  assert.equal(await result, false)
  assert.deepEqual(store.list, ['a'])
  assert.deepEqual(changes.at(-1), ['a'])
  assert.equal(errors.length, 1)
})

test('writes happen in call order', async () => {
  const { store, writes, release } = storeWith({ stored: [] })
  await store.load()
  const first = store.toggle('a')
  const second = store.toggle('b')
  await release()
  await release()
  await Promise.all([first, second])
  assert.deepEqual(writes, [['a'], ['a', 'b']])
  assert.deepEqual(store.list, ['a', 'b'])
})

test('a second load replaces the list', async () => {
  let stored = ['a']
  const store = createFavoritesStore({
    read: async () => stored,
    write: async () => {},
    onChange: () => {},
    onError: () => {},
  })
  await store.load()
  assert.deepEqual(store.list, ['a'])
  stored = ['b', 'c']
  await store.load()
  assert.deepEqual(store.list, ['b', 'c'])
})

test('only a vendor without a reasoning setting is marked as having none', () => {
  assert.equal(hasNoEffortSetting('abacusai'), true)
  assert.equal(hasNoEffortSetting('claude'), false)
  assert.equal(hasNoEffortSetting('codex'), false)
  assert.equal(hasNoEffortSetting('local'), false)
  assert.equal(hasNoEffortSetting(undefined), false)
})
