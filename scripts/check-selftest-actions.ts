// Spec 111 FR-010: the self-test is started from the developer page only. No catalog action starts a
// run or reads its report, so no agent, no external agent and nothing outside the app can.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'

test('no action starts or reads a self-test run (spec 111 FR-010)', () => {
  for (const action of ALL_ACTIONS) {
    assert.ok(!/self-?test/i.test(action.id), action.id)
  }
})
