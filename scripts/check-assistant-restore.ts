// Part of `pnpm check:assistant` (spec 066 FR-002, spec 127 FR-012): when the window switches the
// voice assistant on again after a vault was opened.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { restoreWanted } from '../src/lib/assistant/indicator.ts'

test('after unlock the assistant comes back on only when it was on', () => {
  assert.equal(restoreWanted('true', false, null), true)
  assert.equal(restoreWanted('true', true, null), false, 'already on')
  assert.equal(restoreWanted('false', false, null), false)
  assert.equal(restoreWanted(null, false, null), false, 'off by default')
})

test('opening a vault never raises the question for the microphone (spec 127)', () => {
  const cases = [
    [null, true],
    ['granted', true],
    ['undecided', false],
    ['refused', false],
    ['denied', false],
    ['unknown', false],
  ] as const
  for (const [microphone, expected] of cases) {
    assert.equal(
      restoreWanted('true', false, microphone),
      expected,
      `microphone: ${microphone ?? 'not listed'}`,
    )
  }
})
