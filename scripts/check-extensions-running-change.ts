// Part of `pnpm check:extensions` (spec 110 T102): the question before a change of an extension
// that still runs a backend call.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  asksBeforeChange,
  changeWithRunning,
  endsAlongText,
  escalateUntilSettled,
  type RunningAnswer,
  type RunningWork,
} from '../src/lib/extensions/runningChange.ts'

const idle: RunningWork = { invocations: 0, userWaiting: false, kept: [] }
const busy: RunningWork = {
  invocations: 2,
  userWaiting: false,
  kept: [
    { kind: 'fileWatch', id: 'a' },
    { kind: 'fileWatch', id: 'b' },
    { kind: 'shell', id: 'c' },
  ],
}

function run(work: RunningWork, answer: RunningAnswer) {
  const calls: Array<string | undefined> = []
  let asked = 0
  const result = changeWithRunning({
    readWork: async () => work,
    ask: async () => {
      asked++
      return answer
    },
    act: async (running) => {
      calls.push(running)
      return 'changed'
    },
  })
  return { result, calls, asked: () => asked }
}

test('an idle extension is changed without a question', async () => {
  const { result, calls, asked } = run(idle, 'cancel')
  assert.deepEqual(await result, { done: true, value: 'changed' })
  assert.deepEqual(calls, [undefined])
  assert.equal(asked(), 0)
})

test('kept activity alone is no reason to ask', () => {
  assert.equal(
    asksBeforeChange({ ...idle, kept: [{ kind: 'shell', id: 'x' }] }),
    false,
  )
  assert.equal(asksBeforeChange({ ...idle, invocations: 1 }), true)
})

test('waiting and ending pass the choice on', async () => {
  for (const answer of ['wait', 'end'] as const) {
    const { result, calls } = run(busy, answer)
    assert.deepEqual(await result, { done: true, value: 'changed' })
    assert.deepEqual(calls, [answer])
  }
})

test('cancel changes nothing', async () => {
  const { result, calls } = run(busy, 'cancel')
  assert.deepEqual(await result, { done: false })
  assert.deepEqual(calls, [])
})

test('what ends along is named by kind and count, nothing when empty', () => {
  const describe = (kind: string, n: number) => `${n} ${kind}`
  assert.equal(endsAlongText(busy, describe), '2 fileWatch, 1 shell')
  assert.equal(endsAlongText(idle, describe), null)
})

test('a failing read of the work stops before anything changes', async () => {
  let acted = false
  await assert.rejects(
    changeWithRunning({
      readWork: async () => {
        throw new Error('gone')
      },
      ask: async () => 'wait',
      act: async () => {
        acted = true
      },
    }),
    /gone/,
  )
  assert.equal(acted, false)
})

test('"End now" is repeated until the change is over, so a click before the change reached the gate is not lost', async () => {
  let escalations = 0
  let secondEscalation: () => void = () => {}
  const second = new Promise<void>((resolve) => (secondEscalation = resolve))
  let finish: () => void = () => {}
  const change = new Promise<void>((resolve) => (finish = resolve))
  const ended = escalateUntilSettled(
    change,
    async () => {
      escalations++
      if (escalations === 2) secondEscalation()
    },
    0,
  )
  try {
    await second
    assert.equal(escalations, 2)
  } finally {
    finish()
    await ended
  }
  assert.equal(escalations, 2, 'no escalation after the change is over')
})

test('"End now" stops when the change fails, and a failed escalation does not stop it', async () => {
  let escalations = 0
  let secondEscalation: () => void = () => {}
  const second = new Promise<void>((resolve) => (secondEscalation = resolve))
  let fail: (error: Error) => void = () => {}
  const change = new Promise<void>((_, reject) => (fail = reject))
  const ended = escalateUntilSettled(
    change,
    async () => {
      escalations++
      if (escalations === 2) secondEscalation()
      throw new Error('window closed')
    },
    0,
  )
  try {
    await second
    assert.equal(escalations, 2)
  } finally {
    fail(new Error('the change failed'))
    await ended
  }
})

test('"End now" for a change that is already over escalates once and returns', async () => {
  let escalations = 0
  await escalateUntilSettled(
    Promise.resolve(),
    async () => {
      escalations++
    },
    5,
  )
  assert.equal(escalations, 1)
})
