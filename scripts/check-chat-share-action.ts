// `pnpm check:agent-actions` (spec 125): sharing files through the chat stays with the user.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'

test('no agent shares files through the chat, or ends it (spec 125, spec 056 FR-045)', () => {
  for (const id of ['chat.peer.shareFiles', 'chat.peer.endShare']) {
    const action = ALL_ACTIONS.find((a) => a.id === id)
    assert.equal(action?.scope, 'guardrails', id)
    assert.equal(action?.agentCallable, false, id)
  }
})
