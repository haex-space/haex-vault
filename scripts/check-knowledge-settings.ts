// Part of `pnpm check:settings` (haex-brain T069): what "KI → Wissensbasis" accepts as a typed
// number of days or attempts, how it adds permitted sources (src/lib/settings/knowledge.ts), and
// that no agent can change the settings.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'
import {
  addSources,
  ownSources,
  parseCount,
  reachPattern,
  takesReach,
} from '../src/lib/settings/knowledge.ts'

test('a count is a whole number from 1 to the largest the backend keeps', () => {
  assert.equal(parseCount('3'), 3)
  assert.equal(parseCount(' 30 '), 30)
  assert.equal(parseCount('4294967295'), 4294967295)
  for (const wrong of ['', ' ', '0', '-1', '1.5', '2,5', 'ten', '4294967296']) {
    assert.equal(parseCount(wrong), null, wrong)
  }
})

test('sources are added once, trimmed, and blank ones are not added', () => {
  const sources = ['https://example.org']
  assert.deepEqual(
    addSources(sources, [' https://developer.mozilla.org ', sources[0]!]),
    ['https://example.org', 'https://developer.mozilla.org'],
  )
  assert.equal(addSources(sources, ['https://example.org']), null)
  assert.equal(addSources(sources, ['   ']), null)
  assert.deepEqual(sources, ['https://example.org'], 'the list is not changed')
})

test('a permitted suggestion is not listed again among the own addresses', () => {
  const topics = [{ sources: [{ address: 'https://a.org/*' }] }]
  assert.deepEqual(
    ownSources(['https://a.org/*', 'https://a.org/b', 'https://c.org'], topics),
    ['https://a.org/b', 'https://c.org'],
  )
  assert.deepEqual(ownSources([], topics), [])
})

test('the chosen reach is written as an address pattern', () => {
  const page = 'https://example.org/docs/intro?v=2'
  assert.equal(reachPattern(page, 'page', false), page)
  assert.equal(
    reachPattern(page, 'page', true),
    'https://*.example.org/docs/intro?v=2',
  )
  assert.equal(
    reachPattern(page, 'path', false),
    'https://example.org/docs/intro/*',
  )
  assert.equal(
    reachPattern('https://example.org:8443/docs/', 'path', false),
    'https://example.org:8443/docs/*',
  )
  assert.equal(
    reachPattern('https://example.org/docs//', 'path', false),
    'https://example.org/docs//*',
  )
  assert.equal(reachPattern(page, 'site', false), 'https://example.org/*')
  assert.equal(reachPattern(page, 'site', true), 'https://*.example.org/*')
  assert.equal(
    reachPattern('https://example.org', 'path', false),
    'https://example.org/*',
  )
})

test('a typed wildcard and a local file are taken as typed', () => {
  for (const typed of [
    'https://*.example.org/a',
    'https://example.org/docs/*',
    'notes/a.txt',
  ]) {
    assert.equal(takesReach(typed), false, typed)
    assert.equal(reachPattern(typed, 'site', true), typed)
  }
  assert.equal(takesReach('https://en.wikipedia.org/wiki/A*'), true)
})

test('changing the knowledge base is a guardrail no agent can call (FR-028)', () => {
  const action = ALL_ACTIONS.find((a) => a.id === 'settings.knowledge.set')
  assert.equal(action?.scope, 'guardrails')
  assert.equal(action?.agentCallable, false)
})
