// Part of `pnpm check:extensions`: what an extension keeps running without a frame, and the question
// asked when its last frame closes (src/lib/extensions/backgroundActivity.ts, spec 110 FR-030,
// research R15).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  ActivityTracker,
  asksAtClose,
  closeGuardResult,
  groupByKind,
  type ActivityEvent,
  type ActivityItem,
  type ActivityState,
} from '../src/lib/extensions/backgroundActivity.ts'

const mail: ActivityItem = {
  kind: 'mailWatch',
  id: 'work/INBOX',
  startedAt: 1,
  keepable: true,
}
const job: ActivityItem = {
  kind: 'modelJob',
  id: 'job-1',
  startedAt: 2,
  keepable: false,
}

function event(
  extensionId: string,
  hasBackend: boolean,
  items: ActivityItem[],
): ActivityEvent {
  return { extensionId, hasBackend, items }
}

function entry(extensionId: string, hasBackend: boolean, item: ActivityItem) {
  return { extensionId, extensionName: 'Notes', hasBackend, ...item }
}

test('a snapshot gives the state of every extension it lists', () => {
  const tracker = new ActivityTracker()
  tracker.beginLoad()
  tracker.finishLoad([entry('a', true, mail), entry('a', true, job)])
  assert.equal(tracker.stateOf('a').items.length, 2)
  assert.equal(tracker.stateOf('a').hasBackend, true)
  assert.deepEqual(tracker.stateOf('other'), { hasBackend: false, items: [] })
})

test('an event received while the snapshot loads wins over it', () => {
  const tracker = new ActivityTracker()
  tracker.beginLoad()
  tracker.apply(event('a', true, [mail]))
  // The snapshot was read before the event: it shows nothing.
  tracker.finishLoad([])
  assert.deepEqual(tracker.stateOf('a').items, [mail])
})

test('an event received before the load began is superseded by the snapshot', () => {
  const tracker = new ActivityTracker()
  tracker.apply(event('a', true, [mail]))
  tracker.beginLoad()
  tracker.finishLoad([])
  assert.deepEqual(tracker.stateOf('a').items, [])
})

test('an event after the load replaces the snapshot, and one that ended the last item clears it', () => {
  const tracker = new ActivityTracker()
  tracker.beginLoad()
  tracker.finishLoad([entry('a', true, mail)])
  tracker.apply(event('a', true, []))
  assert.deepEqual(tracker.stateOf('a').items, [])
})

test('the question is asked only for an extension with a backend and something to keep', () => {
  const state = (
    hasBackend: boolean,
    items: ActivityItem[],
  ): ActivityState => ({
    hasBackend,
    items,
  })
  assert.equal(asksAtClose(state(true, [mail])), true)
  assert.equal(asksAtClose(state(false, [mail])), false)
  assert.equal(asksAtClose(state(true, [])), false)
  // A job always ends with its frame and never raises the question.
  assert.equal(asksAtClose(state(true, [job])), false)
})

const describeKind = (kind: string, count: number) => `${count} ${kind}`

test('no question and no unsaved changes: no guard', () => {
  const guard = closeGuardResult({
    state: { hasBackend: true, items: [job] },
    unsaved: false,
    lastFrame: true,
    name: 'Notes',
    describeKind,
    choose: () => assert.fail('nothing was asked'),
  })
  assert.equal(guard, null)
})

test("unsaved changes alone keep today's guard, with no choices", () => {
  const guard = closeGuardResult({
    state: { hasBackend: false, items: [] },
    unsaved: true,
    lastFrame: true,
    name: 'Notes',
    describeKind,
    choose: () => assert.fail('nothing was asked'),
  })
  assert.equal(guard?.reasonKey, 'extensions.frame.closeGuard')
  assert.equal(guard?.choices, undefined)
})

test('the question names the extension and the kinds, and each choice records its answer', () => {
  const answers: boolean[] = []
  const guard = closeGuardResult({
    state: { hasBackend: true, items: [mail, mail, job] },
    unsaved: false,
    lastFrame: true,
    name: 'Notes',
    describeKind,
    choose: (keep) => answers.push(keep),
  })
  assert.equal(guard?.reasonKey, 'extensions.frame.keepQuestion')
  assert.deepEqual(guard?.params, {
    name: 'Notes',
    count: 2,
    kinds: '2 mailWatch',
  })
  assert.deepEqual(
    guard?.choices?.map((c) => c.id),
    ['end', 'keep'],
  )
  guard?.choices?.find((c) => c.id === 'keep')?.select()
  guard?.choices?.find((c) => c.id === 'end')?.select()
  assert.deepEqual(answers, [true, false])
})

test('the question and the unsaved warning are one guard with both', () => {
  const guard = closeGuardResult({
    state: { hasBackend: true, items: [mail] },
    unsaved: true,
    lastFrame: true,
    name: 'Notes',
    describeKind,
    choose: () => {},
  })
  assert.equal(guard?.reasonKey, 'extensions.frame.keepQuestionUnsaved')
  assert.equal(guard?.choices?.length, 2)
})

test('closing a frame that is not the last asks nothing about what is kept', () => {
  const guard = closeGuardResult({
    state: { hasBackend: true, items: [mail] },
    unsaved: false,
    lastFrame: false,
    name: 'Notes',
    describeKind,
    choose: () => assert.fail('nothing was asked'),
  })
  assert.equal(guard, null)
})

test('closing a frame that is not the last still warns about unsaved changes, with no choices', () => {
  const guard = closeGuardResult({
    state: { hasBackend: true, items: [mail] },
    unsaved: true,
    lastFrame: false,
    name: 'Notes',
    describeKind,
    choose: () => assert.fail('nothing was asked'),
  })
  assert.equal(guard?.reasonKey, 'extensions.frame.closeGuard')
  assert.equal(guard?.choices, undefined)
})

test('the list groups items by kind, the longest running first, without changing its input', () => {
  const later: ActivityItem = { ...mail, id: 'home/INBOX', startedAt: 9 }
  const sameTime: ActivityItem = { ...mail, id: 'a/INBOX' }
  const items = [job, later, mail, sameTime]
  assert.deepEqual(groupByKind(items), [
    { kind: 'mailWatch', items: [sameTime, mail, later] },
    { kind: 'modelJob', items: [job] },
  ])
  assert.deepEqual(items, [job, later, mail, sameTime])
  assert.deepEqual(groupByKind([]), [])
})
