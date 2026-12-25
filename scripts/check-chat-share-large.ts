// Part of `pnpm check:chat-state` (spec 125 US1, research R4): what the dialog for files above the
// chat limit asks before it shares them.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { MAX_SHARED_FILES, shareStep } from '../src/lib/chat/shareLarge.ts'

const desktop = { path: '/home/anna/Urlaub.mp4' }
const windows = { path: 'C:\\Users\\Anna\\Urlaub.mp4' }
const picked = { path: 'content://com.android.providers.media/document/7' }
const onPhone = { path: '/storage/emulated/0/Movies/Urlaub.mp4' }

test('a file with a path is only confirmed', () => {
  for (const file of [desktop, windows, onPhone])
    assert.deepEqual(shareStep([file], true, true), { kind: 'confirm' })
})

test('a picked document has to be picked again, one after the other', () => {
  assert.deepEqual(shareStep([onPhone, picked, picked], true, true), {
    kind: 'pick',
    index: 1,
    needsAccess: false,
  })
  assert.deepEqual(shareStep([onPhone, onPhone, picked], true, true), {
    kind: 'pick',
    index: 2,
    needsAccess: false,
  })
})

test('without the access to all files the picker asks for it first', () => {
  for (const access of [false, null])
    assert.deepEqual(shareStep([picked], true, access), {
      kind: 'pick',
      index: 0,
      needsAccess: true,
    })
})

test('without a confirmed address nothing is offered', () => {
  assert.deepEqual(shareStep([picked], false, true), { kind: 'noContact' })
  assert.deepEqual(shareStep([desktop], false, true), { kind: 'noContact' })
})

test('more files than one message takes have to be reduced first', () => {
  const files = Array.from({ length: MAX_SHARED_FILES + 1 }, () => picked)
  assert.deepEqual(shareStep(files, true, true), { kind: 'tooMany' })
  assert.equal(shareStep(files.slice(1), true, true).kind, 'pick')
  const rust = readFileSync('src-tauri/src/chat/peer/envelope.rs', 'utf8')
  assert.match(
    rust,
    new RegExp(`MAX_ATTACHMENTS: usize = ${MAX_SHARED_FILES};`),
  )
})
