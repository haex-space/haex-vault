// Part of `pnpm check:settings` (spec 023-settings-app, moved out of check-settings.ts): the
// overview rows of the categories and the headings the ai overview groups them under.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { overviewGroups, overviewRows } from '../src/lib/settings/registry.ts'

test('overview rows of general (spec 042) and ai; federation has none', () => {
  const rows = (id: Parameters<typeof overviewRows>[0]) =>
    overviewRows(id).map((location) => location.id)
  assert.deepEqual(rows('ai'), [
    'ai.providers',
    'ai.speech',
    'ai.speech.assistant',
    'ai.speech.tones',
    'ai.profiles',
    'ai.memory',
    'ai.access',
    'ai.browser',
    'ai.knowledge',
  ])
  assert.deepEqual(rows('general'), [
    'general.basic',
    'general.about',
    'general.messages',
    'general.appearance',
    'general.dock',
    'general.controller',
    'general.licenses',
    'general.localData',
  ])
  assert.deepEqual(rows('federation'), [])
})

test('the ai overview groups its rows by task, one heading each', () => {
  assert.deepEqual(
    overviewGroups('ai').map((g) => [g.group, g.rows.map((row) => row.id)]),
    [
      ['chat', ['ai.providers']],
      ['speech', ['ai.speech', 'ai.speech.assistant', 'ai.speech.tones']],
      [
        'agents',
        ['ai.profiles', 'ai.memory', 'ai.access', 'ai.browser', 'ai.knowledge'],
      ],
    ],
  )
  // Rows without a group stay one list each, in order.
  assert.deepEqual(
    overviewGroups('general').map((g) => [g.group, g.rows.length]),
    Array.from({ length: 8 }, () => [undefined, 1]),
  )
})
