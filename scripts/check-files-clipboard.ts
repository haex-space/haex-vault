// Part of `pnpm check:files` (spec 044, T049, T050): selection, haex-vault's clipboard, paste and drop
// rules, and the context menus. The context menus and the split view commands are checked in
// `check-files-clipboard-menus.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  isLocked,
  bandBetween,
  bandSelection,
  clickEntry,
  dragOutUriList,
  dragPayload,
  dropOp,
  EMPTY_SELECTION,
  indexesInBand,
  isWithin,
  menuSelection,
  parseDragPayload,
  pasteRefusal,
  pruneSelection,
  sameSource,
  type Selection,
} from '../src/lib/files/clipboard.ts'

const ORDER = ['/x/a', '/x/b', '/x/c', '/x/d']
const CLICK = { toggle: false, range: false, touch: false }
const TAP = { toggle: false, range: false, touch: true }

test('a plain click selects the entry alone and opens nothing', () => {
  const first = clickEntry(EMPTY_SELECTION, '/x/a', ORDER, CLICK)
  assert.equal(first.activate, false)
  assert.deepEqual(first.selection, { paths: ['/x/a'], anchor: '/x/a' })
  const many: Selection = { paths: ['/x/a', '/x/b'], anchor: '/x/a' }
  const other = clickEntry(many, '/x/c', ORDER, CLICK)
  assert.equal(other.activate, false)
  assert.deepEqual(other.selection, { paths: ['/x/c'], anchor: '/x/c' })
})

test('a tap without a selection opens the entry', () => {
  const result = clickEntry(EMPTY_SELECTION, '/x/a', ORDER, TAP)
  assert.equal(result.activate, true)
  assert.deepEqual(result.selection, EMPTY_SELECTION)
})

test('toggle adds and removes; with a selection a tap toggles too', () => {
  let selection: Selection = EMPTY_SELECTION
  ;({ selection } = clickEntry(selection, '/x/a', ORDER, {
    ...CLICK,
    toggle: true,
  }))
  assert.deepEqual(selection.paths, ['/x/a'])
  const plain = clickEntry(selection, '/x/c', ORDER, TAP)
  assert.equal(plain.activate, false)
  assert.deepEqual(plain.selection.paths, ['/x/a', '/x/c'])
  const off = clickEntry(plain.selection, '/x/a', ORDER, TAP)
  assert.deepEqual(off.selection.paths, ['/x/c'])
  const none = clickEntry(off.selection, '/x/c', ORDER, TAP)
  assert.deepEqual(none.selection, EMPTY_SELECTION)
})

test('a range runs from the anchor in folder order, both ways', () => {
  const start: Selection = { paths: ['/x/b'], anchor: '/x/b' }
  const down = clickEntry(start, '/x/d', ORDER, { ...CLICK, range: true })
  assert.deepEqual(down.selection.paths, ['/x/b', '/x/c', '/x/d'])
  const up = clickEntry(start, '/x/a', ORDER, { ...CLICK, range: true })
  assert.deepEqual(up.selection.paths, ['/x/a', '/x/b'])
})

test('a menu acts on the selection when it holds the entry, else on the entry', () => {
  const selection: Selection = { paths: ['/x/a', '/x/b'], anchor: '/x/a' }
  assert.equal(menuSelection(selection, '/x/b'), selection)
  assert.deepEqual(menuSelection(selection, '/x/c').paths, ['/x/c'])
})

test('entries that left the folder leave the selection', () => {
  const selection: Selection = { paths: ['/x/a', '/x/b'], anchor: '/x/b' }
  assert.deepEqual(pruneSelection(selection, ['/x/a']), {
    paths: ['/x/a'],
    anchor: null,
  })
  assert.equal(pruneSelection(selection, ORDER), selection)
})

test('within means the folder itself or below, not a sibling with the same start', () => {
  assert.ok(isWithin('/x/a', '/x/a'))
  assert.ok(isWithin('/x/a/b', '/x/a'))
  assert.ok(!isWithin('/x/ab', '/x/a'))
  assert.ok(isWithin('/anything', '/'))
  assert.ok(isWithin('C:\\Daten\\Fotos', 'C:\\Daten'))
  assert.ok(!isWithin('C:\\DatenAlt', 'C:\\Daten'))
})

test('paste rules across sources: the paths of two sources are not compared', () => {
  const dir = [{ path: '/backup', kind: 'dir' as const }]
  const into = (path: string) => ({ path, haexOwned: false })
  // Storage A `/backup` into storage B `/backup/2026` is not "into itself".
  assert.equal(pasteRefusal('cut', '/', dir, into('/backup/2026'), false), null)
  assert.equal(
    pasteRefusal('copy', '/', dir, into('/backup/2026'), false),
    null,
  )
  // A cut from the root of one storage to the root of another is not "nothing".
  assert.equal(pasteRefusal('cut', '/', dir, into('/'), false), null)
  // The same source keeps both rules.
  assert.equal(
    pasteRefusal('cut', '/', dir, into('/backup/2026'), true),
    'intoItself',
  )
  assert.equal(
    pasteRefusal(
      'cut',
      '/x',
      [{ path: '/x/f', kind: 'file' }],
      into('/x'),
      true,
    ),
    'nothing',
  )
  // haex-vault's own places refuse whatever the source.
  assert.equal(
    pasteRefusal('copy', '/', dir, { path: '/own', haexOwned: true }, false),
    'haexOwned',
  )
  // Leaving the argument out is the same source, as before.
  assert.equal(
    pasteRefusal('cut', '/x', [{ path: '/x/f', kind: 'file' }], into('/x')),
    'nothing',
  )
})

test("a read only target (a share) refuses with its own reason, HaexVault's own place first", () => {
  const file = [{ path: '/x/f', kind: 'file' as const }]
  const into = { path: '/share', haexOwned: false, readOnly: true }
  assert.equal(pasteRefusal('copy', '/x', file, into, false), 'readOnly')
  assert.equal(
    pasteRefusal('copy', '/x', file, { ...into, haexOwned: true }, false),
    'haexOwned',
  )
  assert.ok(isLocked({ haexOwned: false, readOnly: true }))
  assert.ok(isLocked({ haexOwned: true, readOnly: false }))
  assert.ok(!isLocked({ haexOwned: false, readOnly: false }))
  assert.ok(!isLocked(null))
})

test('paste rules: own places, into itself, cut into the same folder', () => {
  const dir = [{ path: '/x/a', kind: 'dir' as const }]
  const file = [{ path: '/x/f', kind: 'file' as const }]
  assert.equal(
    pasteRefusal('copy', '/x', file, { path: '/own', haexOwned: true }),
    'haexOwned',
  )
  assert.equal(
    pasteRefusal('copy', '/x', dir, { path: '/x/a/b', haexOwned: false }),
    'intoItself',
  )
  assert.equal(
    pasteRefusal('cut', '/x', dir, { path: '/x/a', haexOwned: false }),
    'intoItself',
  )
  assert.equal(
    pasteRefusal('cut', '/x', file, { path: '/x', haexOwned: false }),
    'nothing',
  )
  assert.equal(
    pasteRefusal('copy', '/x', file, { path: '/x', haexOwned: false }),
    null,
    'a copy into the same folder keeps both',
  )
  assert.equal(
    pasteRefusal('cut', '/x', dir, { path: '/y', haexOwned: false }),
    null,
  )
})

test('a drop moves within a source and copies with the copy key or across sources', () => {
  const keys = { ctrl: false, alt: false, mac: false }
  assert.equal(dropOp(true, keys), 'cut')
  assert.equal(dropOp(true, { ...keys, ctrl: true }), 'copy')
  assert.equal(dropOp(true, { ...keys, mac: true, ctrl: true }), 'cut')
  assert.equal(dropOp(true, { ...keys, mac: true, alt: true }), 'copy')
  assert.equal(dropOp(false, keys), 'copy')
})

test('a drag payload survives the trip and foreign text is refused', () => {
  const payload = {
    source: { kind: 'device' },
    folder: '/x',
    items: [{ path: '/x/a', kind: 'dir' as const }],
  }
  assert.deepEqual(parseDragPayload(dragPayload(payload)), payload)
  for (const text of [
    '',
    null,
    'nope',
    '{}',
    '{"source":{"kind":"device"},"folder":"/x","items":[]}',
    '{"source":{"kind":"device"},"folder":"/x","items":[{"path":"/x/a","kind":"link"}]}',
  ])
    assert.equal(parseDragPayload(text), null, String(text))
})

const LIST = { columns: 1, cellWidth: Infinity, cellHeight: 40 }
const GRID = { columns: 3, cellWidth: 100, cellHeight: 100 }

test('a band is the same from every corner', () => {
  const box = { left: 10, top: 20, right: 50, bottom: 80 }
  assert.deepEqual(bandBetween({ x: 10, y: 20 }, { x: 50, y: 80 }), box)
  assert.deepEqual(bandBetween({ x: 50, y: 80 }, { x: 10, y: 20 }), box)
  assert.deepEqual(bandBetween({ x: 50, y: 20 }, { x: 10, y: 80 }), box)
})

test('a band over the list touches the rows it crosses', () => {
  // Rows are 40 high: a band from y 30 to y 90 crosses rows 0, 1 and 2.
  const band = { left: 5, top: 30, right: 20, bottom: 90 }
  assert.deepEqual(indexesInBand(band, LIST, 10), [0, 1, 2])
  const inside = { left: 5, top: 45, right: 20, bottom: 50 }
  assert.deepEqual(indexesInBand(inside, LIST, 10), [1])
})

test('a band over the grid touches the cells in its rectangle', () => {
  // Cells are 100 x 100, three per row: x 50-150 spans columns 0-1, y 50-150 rows 0-1.
  const band = { left: 50, top: 50, right: 150, bottom: 150 }
  assert.deepEqual(indexesInBand(band, GRID, 9), [0, 1, 3, 4])
})

test('a band stops at the last entry and past the columns', () => {
  const tall = { left: 0, top: 0, right: 300, bottom: 1000 }
  assert.deepEqual(indexesInBand(tall, GRID, 4), [0, 1, 2, 3])
  const beside = { left: 320, top: 0, right: 400, bottom: 100 }
  assert.deepEqual(indexesInBand(beside, GRID, 9), [])
  const below = { left: 0, top: 500, right: 50, bottom: 600 }
  assert.deepEqual(indexesInBand(below, LIST, 3), [])
  assert.deepEqual(indexesInBand(tall, GRID, 0), [])
})

test('a band replaces the selection, with a key it adds to it', () => {
  const base: Selection = { paths: ['/x/a'], anchor: '/x/a' }
  assert.deepEqual(bandSelection(base, ['/x/c', '/x/d'], false), {
    paths: ['/x/c', '/x/d'],
    anchor: '/x/c',
  })
  assert.deepEqual(bandSelection(base, ['/x/a', '/x/c'], true), {
    paths: ['/x/a', '/x/c'],
    anchor: '/x/a',
  })
  assert.deepEqual(bandSelection(base, [], false), EMPTY_SELECTION)
})

test('two source references are the same source when they name the same place', () => {
  assert.equal(sameSource({ kind: 'device' }, { kind: 'device' }), true)
  assert.equal(
    sameSource(
      { kind: 'storage', storageId: 'abc' },
      { kind: 'storage', storageId: 'abc' },
    ),
    true,
  )
  assert.equal(
    sameSource(
      { kind: 'storage', storageId: 'abc' },
      { kind: 'storage', storageId: 'abd' },
    ),
    false,
  )
  assert.equal(
    sameSource({ kind: 'device' }, { kind: 'storage', storageId: 'abc' }),
    false,
  )
})

const OUT = { haexOwned: false, noAccess: false, encrypted: null }

test('a drag out carries the device files as an encoded uri list', () => {
  const list = dragOutUriList({ kind: 'device' }, [
    { ...OUT, path: '/home/u/a b.txt' },
    { ...OUT, path: '/home/u/Ärger #1' },
  ])
  assert.equal(
    list,
    'file:///home/u/a%20b.txt\r\nfile:///home/u/%C3%84rger%20%231\r\n',
  )
})

test('a drag out leaves out haex-vault places, encrypted and denied entries', () => {
  const list = dragOutUriList({ kind: 'device' }, [
    { ...OUT, path: '/x/own', haexOwned: true },
    { ...OUT, path: '/x/enc', encrypted: { folder: true } },
    { ...OUT, path: '/x/denied', noAccess: true },
    { ...OUT, path: '/x/ok' },
  ])
  assert.equal(list, 'file:///x/ok\r\n')
})

test('a drag out carries nothing from a storage or when no entry may go', () => {
  assert.equal(
    dragOutUriList({ kind: 'storage' }, [{ ...OUT, path: 'a/b' }]),
    null,
  )
  assert.equal(
    dragOutUriList({ kind: 'device' }, [
      { ...OUT, path: '/x', haexOwned: true },
    ]),
    null,
  )
})
