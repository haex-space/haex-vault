// Part of `pnpm check:settings` (haex-brain T069): what "KI → Wissensbasis" accepts as a typed
// number of days or attempts, how it adds a permitted source (src/lib/settings/knowledge.ts), and
// that no agent can change the settings.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'
import { addSource, parseCount } from '../src/lib/settings/knowledge.ts'

test('a count is a whole number from 1 to the largest the backend keeps', () => {
  assert.equal(parseCount('3'), 3)
  assert.equal(parseCount(' 30 '), 30)
  assert.equal(parseCount('4294967295'), 4294967295)
  for (const wrong of ['', ' ', '0', '-1', '1.5', '2,5', 'ten', '4294967296']) {
    assert.equal(parseCount(wrong), null, wrong)
  }
})

test('a source is added once, trimmed, and a blank one is not added', () => {
  const sources = ['https://example.org']
  assert.deepEqual(addSource(sources, ' https://developer.mozilla.org '), [
    'https://example.org',
    'https://developer.mozilla.org',
  ])
  assert.equal(addSource(sources, 'https://example.org'), null)
  assert.equal(addSource(sources, '   '), null)
  assert.deepEqual(sources, ['https://example.org'], 'the list is not changed')
})

test('changing the knowledge base is a guardrail no agent can call (FR-028)', () => {
  const action = ALL_ACTIONS.find((a) => a.id === 'settings.knowledge.set')
  assert.equal(action?.scope, 'guardrails')
  assert.equal(action?.agentCallable, false)
})
