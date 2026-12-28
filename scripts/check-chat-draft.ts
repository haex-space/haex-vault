// Part of `pnpm check:chat-state` (spec 008 FR-004): dictation follows what is already in the
// message field, and a send takes only what was sent out of it.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { appendTranscript, draftAfterSend } from '../src/lib/chat/draft.ts'

test('a transcript follows the typed draft with one separator', () => {
  assert.equal(appendTranscript('', 'hallo'), 'hallo')
  assert.equal(appendTranscript('  ', 'hallo'), 'hallo')
  assert.equal(appendTranscript('Bitte', ' komm'), 'Bitte komm')
  assert.equal(appendTranscript('Bitte ', 'komm'), 'Bitte komm')
  assert.equal(appendTranscript('Erstens\n', 'zweitens'), 'Erstens\nzweitens')
})

test('what was added while a send ran stays, the sent text does not', () => {
  assert.equal(draftAfterSend('hallo', 'hallo'), '')
  assert.equal(draftAfterSend('hallo und du', 'hallo'), 'und du')
  assert.equal(draftAfterSend('halloween', 'hallo'), 'halloween')
  assert.equal(draftAfterSend('anderes', 'hallo'), 'anderes')
})
