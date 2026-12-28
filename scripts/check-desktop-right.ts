// The rights group `desktop` as the window edits it (spec 126 T025).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { rightsDraftOf, rightsOf } from '../src/lib/agents/rights.ts'

test('the level of the screen survives a change of another group', () => {
  for (const desktop of ['look', 'operate'] as const) {
    const draft = rightsDraftOf({ operate: {}, desktop })
    assert.equal(draft.desktop, desktop)
    assert.equal(rightsOf({ ...draft, commands: true }).desktop, desktop)
  }
})

test('nothing is the default, and it is left out', () => {
  assert.equal(rightsDraftOf(null).desktop, 'off')
  assert.deepEqual(rightsOf(rightsDraftOf({ operate: {} })), { operate: {} })
})
