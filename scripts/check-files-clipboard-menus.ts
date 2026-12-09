// Part of `pnpm check:files` (spec 044, T049, T050): the context menus of the file lists and the
// split view commands. The selection, paste and drop rules are checked in `check-files-clipboard.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { entriesMenu, folderMenu, pinMenu } from '../src/lib/files/menus.ts'

const ids = (entries: ReturnType<typeof entriesMenu>) =>
  entries.flatMap((entry) =>
    'separator' in entry ? [] : [`${entry.id}${entry.disabled ? '-' : ''}`],
  )

test('the menu of one file opens, selects, copies, renames and deletes', () => {
  assert.deepEqual(
    ids(
      entriesMenu({
        count: 1,
        singleFile: true,
        readOnly: false,
        selecting: false,
      }),
    ),
    [
      'open',
      'openSystem',
      'openWith',
      'select',
      'copy',
      'cut',
      'rename',
      'delete',
    ],
  )
})

test('without system apps (Android) a file cannot open with one', () => {
  assert.deepEqual(
    ids(
      entriesMenu({
        count: 1,
        singleFile: true,
        readOnly: false,
        selecting: false,
        systemApps: false,
      }),
    ),
    ['open', 'select', 'copy', 'cut', 'rename', 'delete'],
  )
})

test('several entries cannot be renamed; in own places only copying is left', () => {
  assert.deepEqual(
    ids(
      entriesMenu({
        count: 3,
        singleFile: false,
        readOnly: false,
        selecting: true,
      }),
    ),
    ['copy', 'cut', 'rename-', 'delete'],
  )
  assert.deepEqual(
    ids(
      entriesMenu({
        count: 1,
        singleFile: false,
        readOnly: true,
        selecting: false,
      }),
    ),
    ['open', 'select', 'copy', 'cut-', 'rename-', 'delete-'],
  )
})

test('a pin command shows for one folder only, and for the open folder (spec 071 FR-003)', () => {
  const base = { readOnly: false, selecting: false }
  assert.deepEqual(
    ids(entriesMenu({ ...base, count: 1, singleFile: false, pin: 'pin' })),
    ['open', 'pin', 'select', 'copy', 'cut', 'rename', 'delete'],
  )
  assert.deepEqual(
    ids(entriesMenu({ ...base, count: 1, singleFile: false, pin: 'unpin' })),
    ['open', 'unpin', 'select', 'copy', 'cut', 'rename', 'delete'],
  )
  // Several entries: no pin, even if the caller offered one.
  assert.deepEqual(
    ids(entriesMenu({ ...base, count: 2, singleFile: false, pin: 'pin' })),
    ['select', 'copy', 'cut', 'rename-', 'delete'],
  )
  assert.deepEqual(
    ids(folderMenu({ readOnly: false, canPaste: true, pin: 'pin' })),
    ['newFolder', 'newFile', 'paste', 'pin'],
  )
  assert.deepEqual(ids(pinMenu()), ['unpin'])
})

test('the sync rule command shows for one entry and for the open folder, after the pin (spec 073)', () => {
  const base = { readOnly: false, selecting: false }
  assert.deepEqual(
    ids(
      entriesMenu({
        ...base,
        count: 1,
        singleFile: false,
        pin: 'pin',
        syncRule: true,
      }),
    ),
    ['open', 'pin', 'syncRule', 'select', 'copy', 'cut', 'rename', 'delete'],
  )
  assert.deepEqual(
    ids(entriesMenu({ ...base, count: 1, singleFile: true, syncRule: true })),
    [
      'open',
      'openSystem',
      'openWith',
      'syncRule',
      'select',
      'copy',
      'cut',
      'rename',
      'delete',
    ],
    'a file entry has it too',
  )
  assert.deepEqual(
    ids(entriesMenu({ ...base, count: 1, singleFile: false })),
    ['open', 'select', 'copy', 'cut', 'rename', 'delete'],
    'without the flag there is none',
  )
  assert.deepEqual(
    ids(
      entriesMenu({
        ...base,
        count: 2,
        singleFile: false,
        syncRule: true,
      }),
    ),
    ['select', 'copy', 'cut', 'rename-', 'delete'],
    'several entries: none, even if the caller offered it',
  )
  assert.deepEqual(
    ids(
      folderMenu({
        readOnly: false,
        canPaste: true,
        pin: 'pin',
        syncRule: true,
      }),
    ),
    ['newFolder', 'newFile', 'paste', 'pin', 'syncRule'],
  )
  assert.deepEqual(
    ids(folderMenu({ readOnly: false, canPaste: true, syncRule: true })),
    ['newFolder', 'newFile', 'paste', 'syncRule'],
    'stands alone behind the separator when the folder cannot be pinned',
  )
  assert.deepEqual(ids(folderMenu({ readOnly: false, canPaste: true })), [
    'newFolder',
    'newFile',
    'paste',
  ])
  const syncRule = entriesMenu({
    ...base,
    count: 1,
    singleFile: false,
    syncRule: true,
  }).find((entry) => 'id' in entry && entry.id === 'syncRule')
  assert.ok(syncRule && 'labelKey' in syncRule)
  assert.equal(syncRule.labelKey, 'files.actions.syncRule')
  assert.equal(syncRule.shortcut, undefined)
})

test('the folder menu creates and pastes where it may', () => {
  assert.deepEqual(ids(folderMenu({ readOnly: false, canPaste: true })), [
    'newFolder',
    'newFile',
    'paste',
  ])
  assert.deepEqual(ids(folderMenu({ readOnly: false, canPaste: false })), [
    'newFolder',
    'newFile',
    'paste-',
  ])
  assert.deepEqual(ids(folderMenu({ readOnly: true, canPaste: true })), [
    'newFolder-',
    'newFile-',
    'paste-',
  ])
})

test('one entry of this device can be shared with contacts (spec 056)', () => {
  assert.deepEqual(
    ids(
      entriesMenu({
        count: 1,
        singleFile: false,
        readOnly: false,
        selecting: false,
        shareable: true,
      }),
    ),
    ['open', 'share', 'select', 'copy', 'cut', 'rename', 'delete'],
  )
  assert.ok(
    !ids(
      entriesMenu({
        count: 2,
        singleFile: false,
        readOnly: false,
        selecting: true,
        shareable: true,
      }),
    ).includes('share'),
    'one entry at a time',
  )
})

test('the split view adds copying and moving into the other panel, after copy and cut', () => {
  const input = {
    count: 2,
    singleFile: false,
    readOnly: false,
    selecting: true,
  }
  assert.deepEqual(ids(entriesMenu({ ...input, split: true })), [
    'copy',
    'cut',
    'copyToOther',
    'moveToOther',
    'rename-',
    'delete',
  ])
  // Without the split view the menu is the one it was.
  assert.deepEqual(ids(entriesMenu(input)), [
    'copy',
    'cut',
    'rename-',
    'delete',
  ])
  assert.deepEqual(entriesMenu({ ...input, split: false }), entriesMenu(input))
})

test('the two commands name F5 and F6 and follow the write rules', () => {
  const input = {
    count: 1,
    singleFile: true,
    readOnly: false,
    selecting: false,
    split: true,
  }
  const entries = entriesMenu(input)
  const copyTo = entries.find(
    (entry) => 'id' in entry && entry.id === 'copyToOther',
  )
  const moveTo = entries.find(
    (entry) => 'id' in entry && entry.id === 'moveToOther',
  )
  assert.deepEqual(copyTo && 'shortcut' in copyTo && copyTo.shortcut, {
    key: 'F5',
  })
  assert.deepEqual(moveTo && 'shortcut' in moveTo && moveTo.shortcut, {
    key: 'F6',
  })
  assert.equal(ids(entries).filter((id) => id.endsWith('ToOther-')).length, 0)
  // The other panel is read only: nothing goes there.
  assert.deepEqual(
    ids(entriesMenu({ ...input, readOnlyTarget: true })).filter((id) =>
      id.includes('ToOther'),
    ),
    ['copyToOther-', 'moveToOther-'],
  )
  // The open place is read only (haex-vault's own): it may be copied from, not moved from.
  assert.deepEqual(
    ids(entriesMenu({ ...input, readOnly: true })).filter((id) =>
      id.includes('ToOther'),
    ),
    ['copyToOther', 'moveToOther-'],
  )
  // Nothing selected: neither.
  assert.deepEqual(
    ids(entriesMenu({ ...input, count: 0 })).filter((id) =>
      id.includes('ToOther'),
    ),
    ['copyToOther-', 'moveToOther-'],
  )
})
