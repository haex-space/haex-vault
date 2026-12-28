// Part of `pnpm check:chat-state` (spec 008 FR-004): dictation follows what is already in the
// message field, and a failed send puts
// its text back without losing what was typed meanwhile.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  appendTranscript,
  restoreAfterFailedSend,
} from '../src/lib/chat/draft.ts'

test('a transcript follows the typed draft with one separator', () => {
  assert.equal(appendTranscript('', 'hallo'), 'hallo')
  assert.equal(appendTranscript('  ', 'hallo'), 'hallo')
  assert.equal(appendTranscript('Bitte', ' komm'), 'Bitte komm')
  assert.equal(appendTranscript('Bitte ', 'komm'), 'Bitte komm')
  assert.equal(appendTranscript('Erstens\n', 'zweitens'), 'Erstens\nzweitens')
})

test('a failed send puts its text back before what was typed meanwhile', () => {
  assert.equal(restoreAfterFailedSend('', 'hallo '), 'hallo ')
  assert.equal(restoreAfterFailedSend('und du', 'hallo'), 'hallo und du')
  assert.equal(
    restoreAfterFailedSend('hallo again', 'hallo'),
    'hallo hallo again',
  )
  assert.equal(restoreAfterFailedSend('welt', 'hallo\n'), 'hallo\nwelt')
})
