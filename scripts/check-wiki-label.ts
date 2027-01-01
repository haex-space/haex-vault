// Part of `pnpm check:wiki` (spec 133, US3): the label a place names is read back as it was picked.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  labelLocation,
  labelOf,
  labelText,
  type WikiLabel,
} from '../src/lib/wiki/label.ts'
import { formatLocation, parseLocation } from '../src/lib/wm/navigation.ts'

test('a label survives the way through a stored location', () => {
  const labels: WikiLabel[] = [
    { kind: 'tag', tag: 'physik/mechanik' },
    { kind: 'property', key: 'status', value: 'fast & fertig = ja?' },
    { kind: 'property', key: 'offen', value: '' },
  ]
  for (const label of labels) {
    const stored = parseLocation(formatLocation(labelLocation(label)))
    assert.equal(stored.path, '/')
    assert.deepEqual(labelOf(stored.query), label)
  }
})

test('a place without a label has none, also with a search', () => {
  assert.equal(labelOf({}), null)
  assert.equal(labelOf({ q: 'Pendel' }), null)
})

test('a label reads as in the text, and a key without a value says so', () => {
  assert.equal(labelText({ kind: 'tag', tag: 'physik' }), '#physik')
  const status = { kind: 'property' as const, key: 'status' }
  assert.equal(labelText({ ...status, value: 'offen' }), 'status: offen')
  assert.equal(labelText({ ...status, value: '' }), 'status: –')
})
