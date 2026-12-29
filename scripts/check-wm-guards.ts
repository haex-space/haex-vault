// Run with `pnpm check:wm-state`. What a close guard is told (spec 110 FR-030): the tabs the
// action closes together, so an extension's guard can tell whether its frame is the last one that
// closes, whether the user closes one tab, a whole window or a workspace.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  requestConfirmation,
  resolvePending,
  usePendingCloseConfirmation,
} from '../src/composables/useWmCloseConfirm.ts'
import { createWmGuards } from '../src/stores/wmGuards.ts'
import type { CloseContext, WmState } from '../src/lib/wm/types.ts'

function tab(id: string) {
  return { id, appId: 'extension.notes' }
}

const state = {
  windows: [
    { id: 'w1', workspaceId: 'ws', tabs: [tab('t1'), tab('t2')] },
    { id: 'w2', workspaceId: 'ws', tabs: [tab('t3')] },
    { id: 'w3', workspaceId: 'other', tabs: [tab('t4')] },
  ],
} as unknown as WmState

/** Guards that record what they were told, by tab. */
function recording() {
  const told = new Map<string, string[]>()
  const guards = createWmGuards(state, (tabId) => (context: CloseContext) => {
    told.set(tabId, [...context.closing].sort())
    return null
  })
  return { told, guards }
}

test('closing one tab tells its guard about that tab alone', () => {
  const { told, guards } = recording()
  guards.guardResultForTab('t2')
  assert.deepEqual([...told], [['t2', ['t2']]])
})

test('closing a window tells every guard of it about all of its tabs', () => {
  const { told, guards } = recording()
  guards.guardResultsFor('w1')
  assert.deepEqual(
    [...told],
    [
      ['t1', ['t1', 't2']],
      ['t2', ['t1', 't2']],
    ],
  )
})

test('deleting a workspace tells every guard about the tabs of all its windows, and no other', () => {
  const { told, guards } = recording()
  guards.guardResultsForWorkspace('ws')
  assert.deepEqual([...told.keys()].sort(), ['t1', 't2', 't3'])
  for (const closing of told.values())
    assert.deepEqual(closing, ['t1', 't2', 't3'])
})

test('the results of the guards are collected as before', () => {
  const guards = createWmGuards(
    state,
    (tabId) => () =>
      tabId === 't1' ? { reasonKey: 'a', confirmAsync: async () => {} } : null,
  )
  assert.deepEqual(
    guards.guardResultsFor('w1').map((r) => r.reasonKey),
    ['a'],
  )
  assert.equal(guards.guardResultForTab('t3'), null)
})

test('a second close request is declined and leaves the open confirmation alone', async () => {
  const first = requestConfirmation([{ reasonKey: 'first' }])
  assert.equal(await requestConfirmation([{ reasonKey: 'second' }]), false)
  assert.equal(
    usePendingCloseConfirmation().value?.reasons[0]?.reasonKey,
    'first',
  )
  resolvePending(true)
  assert.equal(await first, true)
})

const answered = (ids: string[], log: string[]) =>
  ids.map((id) => ({ id, labelKey: id, select: () => void log.push(id) }))

/** The open dialog: its reasons and a click on one of its buttons. */
async function answerAsync(id?: string) {
  const reasons = usePendingCloseConfirmation().value?.reasons ?? []
  for (const reason of reasons)
    reason.choices?.find((choice) => choice.id === id)?.select()
  resolvePending(true)
  await new Promise((resolve) => setImmediate(resolve))
  return reasons.map((reason) => reason.reasonKey)
}

test('reasons with different answers are asked one after the other', async () => {
  const log: string[] = []
  const done = requestConfirmation([
    { reasonKey: 'contact', choices: answered(['discard', 'save'], log) },
    { reasonKey: 'password' },
    { reasonKey: 'backend', choices: answered(['end', 'keep'], log) },
  ])
  assert.deepEqual(await answerAsync(), ['password'])
  assert.deepEqual(await answerAsync('save'), ['contact'])
  assert.deepEqual(log, [], 'no choice takes effect before all are answered')
  assert.deepEqual(await answerAsync('keep'), ['backend'])
  assert.equal(await done, true)
  assert.deepEqual(log, ['save', 'keep'])
})

test('declining a later question declines the close and drops earlier answers', async () => {
  const log: string[] = []
  const done = requestConfirmation([
    { reasonKey: 'contact', choices: answered(['discard', 'save'], log) },
    { reasonKey: 'backend', choices: answered(['end', 'keep'], log) },
  ])
  await answerAsync('discard')
  resolvePending(false)
  assert.equal(await done, false)
  assert.deepEqual(log, [])
  assert.equal(usePendingCloseConfirmation().value, null)
})
