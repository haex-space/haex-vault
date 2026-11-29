// Run with `node --test scripts/check-chat-queue.ts`. The rules of the message queue (spec 072 US9,
// tasks T156/T163/T167): pure state in, state out, so every case replays without a window. The window
// flow on top of them (Enter while busy, the drain after a turn, the return after an error) is replayed
// through the real page in `scripts/check-chat-queue-flow.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  adopt,
  clearWithdrawing,
  consumed,
  emptyQueue,
  enqueue,
  entriesOf,
  markPromoting,
  markWithdrawing,
  MAX_QUEUED_PER_CONVERSATION,
  mergeDrafts,
  NEW_CONVERSATION,
  offersSendNow,
  onCtrlEnter,
  onEnter,
  release,
  resetMarks,
  turnEnded,
  unmark,
  withdraw,
  withdrawalAnswered,
  type QueueState,
} from '../src/lib/chat/messageQueue.ts'

type Attachment = { path: string; id?: string }

const none = { text: '', attachments: [] as Attachment[] }

function add(
  state: QueueState<Attachment>,
  threadId: string,
  text: string,
  attachments: Attachment[] = [],
  key = `key-${text}`,
) {
  const result = enqueue(state, {
    key,
    threadId,
    text,
    attachments,
    effort: null,
  })
  assert.equal(result.accepted, true, `${text} is accepted`)
  return result.state
}

function texts(state: QueueState<Attachment>, threadId: string) {
  return entriesOf(state, threadId).map((entry) => entry.text)
}

test('entries of a conversation keep the order they were typed in, across conversations', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'one')
  state = add(state, 'b', 'two')
  state = add(state, 'a', 'three')

  assert.deepEqual(texts(state, 'a'), ['one', 'three'])
  assert.deepEqual(texts(state, 'b'), ['two'])
})

test('a conversation holds at most ten entries, the eleventh is refused and the state stays', () => {
  let state = emptyQueue<Attachment>()
  for (let n = 0; n < MAX_QUEUED_PER_CONVERSATION; n++)
    state = add(state, 'a', `m${n}`)

  const refused = enqueue(state, {
    key: 'eleventh',
    threadId: 'a',
    text: 'one too many',
    attachments: [],
    effort: null,
  })

  assert.equal(refused.accepted, false)
  assert.equal(refused.state, state)
  // Another conversation has its own room.
  assert.equal(
    enqueue(state, {
      key: 'other',
      threadId: 'b',
      text: 'fits',
      attachments: [],
      effort: null,
    }).accepted,
    true,
  )
})

test('an empty message is not queued and a key already queued is not queued twice', () => {
  const state = emptyQueue<Attachment>()
  assert.equal(
    enqueue(state, {
      key: 'k',
      threadId: 'a',
      text: '   ',
      attachments: [],
      effort: null,
    }).accepted,
    false,
  )
  const once = add(state, 'a', 'same', [], 'k')
  const twice = enqueue(once, {
    key: 'k',
    threadId: 'a',
    text: 'same',
    attachments: [],
    effort: null,
  })
  assert.equal(twice.accepted, true)
  assert.equal(entriesOf(twice.state, 'a').length, 1)
})

test('each conversation sends its first entry after its own turn, in typed order, and the next one only after that turn', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'a1')
  state = add(state, 'b', 'b1')
  state = add(state, 'a', 'a2')

  const first = turnEnded(state, 'a', 'complete', { isOpen: true, draft: none })
  assert.equal(first.kind, 'send')
  assert.equal(first.kind === 'send' && first.entry.text, 'a1')
  // The conversation b is untouched by the end of a's turn; no order across conversations.
  assert.deepEqual(texts(first.state, 'b'), ['b1'])
  assert.deepEqual(texts(first.state, 'a'), ['a2'])

  const second = turnEnded(first.state, 'a', 'complete', {
    isOpen: true,
    draft: none,
  })
  assert.equal(second.kind === 'send' && second.entry.text, 'a2')
  const done = turnEnded(second.state, 'a', 'complete', {
    isOpen: true,
    draft: none,
  })
  assert.equal(done.kind, 'none')
})

test('a stop touches no entry: the turn ends as cancelled and the first entry starts the next turn', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'queued before the stop')
  state = add(state, 'a', 'and another')

  const after = turnEnded(state, 'a', 'cancelled', {
    isOpen: true,
    draft: none,
  })

  assert.equal(after.kind, 'send')
  assert.equal(
    after.kind === 'send' && after.entry.text,
    'queued before the stop',
  )
  assert.deepEqual(texts(after.state, 'a'), ['and another'])
})

test('the round cap ends a turn normally: the queue goes on', () => {
  const state = add(emptyQueue<Attachment>(), 'a', 'next')
  const after = turnEnded(state, 'a', 'tool_limit_reached', {
    isOpen: true,
    draft: none,
  })
  assert.equal(after.kind, 'send')
})

test('an unconsumed injection keeps its place and loses its mark when the turn ends', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'first')
  state = add(state, 'a', 'handed over')
  state = markPromoting(state, 'key-handed over')
  assert.equal(entriesOf(state, 'a')[1]?.promoting, true)

  const reset = resetMarks(state, 'a')

  assert.deepEqual(texts(reset, 'a'), ['first', 'handed over'])
  assert.equal(
    entriesOf(reset, 'a').every((e) => !e.promoting),
    true,
  )
  // Through the end of the turn, the marked entry goes out as an ordinary turn in its place.
  const after = turnEnded(state, 'a', 'complete', { isOpen: true, draft: none })
  assert.equal(after.kind === 'send' && after.entry.text, 'first')
  assert.equal(
    entriesOf(after.state, 'a').every((e) => !e.promoting),
    true,
  )
})

test('promotion keeps the key, the host saying no running turn takes the mark off, and the report removes the chip', () => {
  let state = add(emptyQueue<Attachment>(), 'a', 'now', [], 'the-key')
  state = markPromoting(state, 'the-key')
  assert.equal(entriesOf(state, 'a')[0]?.key, 'the-key')
  assert.equal(entriesOf(state, 'a')[0]?.promoting, true)

  const refused = unmark(state, 'the-key')
  assert.equal(entriesOf(refused, 'a')[0]?.promoting, false)
  assert.equal(entriesOf(refused, 'a')[0]?.key, 'the-key')

  assert.deepEqual(entriesOf(consumed(state, 'the-key'), 'a'), [])
})

test('the X removes a queued entry and a marked one alike', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'queued')
  state = add(state, 'a', 'marked')
  state = markPromoting(state, 'key-marked')

  state = withdraw(state, 'key-queued')
  assert.deepEqual(texts(state, 'a'), ['marked'])
  state = withdraw(state, 'key-marked')
  assert.deepEqual(texts(state, 'a'), [])
})

test('an entry being taken back from the turn is never sent or returned by the end of that turn', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'first')
  state = add(state, 'a', 'taken back')
  state = markPromoting(state, 'key-taken back')
  state = markWithdrawing(state, 'key-taken back')

  const normal = turnEnded(state, 'a', 'complete', {
    isOpen: true,
    draft: none,
  })
  assert.equal(normal.kind === 'send' && normal.entry.text, 'first')
  assert.deepEqual(texts(normal.state, 'a'), [], 'the taken-back one is gone')

  const alone = turnEnded(
    markWithdrawing(
      markPromoting(add(emptyQueue<Attachment>(), 'a', 'only'), 'key-only'),
      'key-only',
    ),
    'a',
    'cancelled',
    { isOpen: true, draft: none },
  )
  assert.equal(alone.kind, 'none', 'nothing goes out')
  assert.deepEqual(texts(alone.state, 'a'), [])

  const failed = turnEnded(state, 'a', 'error', {
    isOpen: true,
    draft: none,
  })
  assert.equal(failed.kind === 'return' && failed.draft.text, 'first')
})

test('the host answering a withdrawal: taken back removes the entry, refused keeps a marked one and drops an unmarked one', () => {
  const marked = markWithdrawing(
    markPromoting(add(emptyQueue<Attachment>(), 'a', 'x', [], 'k'), 'k'),
    'k',
  )

  assert.deepEqual(texts(withdrawalAnswered(marked, 'k', true), 'a'), [])
  // The turn took it: the chip stays, still being withdrawn, until the turn reports it.
  const kept = withdrawalAnswered(marked, 'k', false)
  assert.deepEqual(texts(kept, 'a'), ['x'])
  assert.equal(entriesOf(kept, 'a')[0]?.withdrawing, true)
  assert.deepEqual(entriesOf(consumed(kept, 'k'), 'a'), [])
  // The turn ended meanwhile and reset the mark without taking it: it was never stored.
  assert.deepEqual(
    texts(withdrawalAnswered(unmark(marked, 'k'), 'k', false), 'a'),
    [],
  )
  // A call that failed leaves an ordinary handed-over chip.
  assert.equal(
    entriesOf(clearWithdrawing(marked, 'k'), 'a')[0]?.withdrawing,
    false,
  )
  // An entry that is gone already is not an error.
  assert.equal(
    withdrawalAnswered(emptyQueue<Attachment>(), 'k', true).entries.length,
    0,
  )
})

test('where a message can be injected: Ctrl+Enter acts as Enter for a delegate or a model that cannot take it', () => {
  assert.equal(onEnter({ turnRunning: false }), 'send')
  assert.equal(onEnter({ turnRunning: true }), 'queue')

  assert.equal(onCtrlEnter({ turnRunning: false, injectable: true }), 'send')
  assert.equal(onCtrlEnter({ turnRunning: true, injectable: true }), 'inject')
  assert.equal(onCtrlEnter({ turnRunning: true, injectable: false }), 'queue')
  assert.equal(onCtrlEnter({ turnRunning: false, injectable: false }), 'send')
})

test('"Jetzt senden" is offered only with a running turn, an injectable model and an entry not marked yet', () => {
  const entry = { promoting: false }
  assert.equal(
    offersSendNow({ turnRunning: true, injectable: true }, entry),
    true,
  )
  assert.equal(
    offersSendNow({ turnRunning: true, injectable: false }, entry),
    false,
    'a delegate or an adapter that cannot take it',
  )
  assert.equal(
    offersSendNow({ turnRunning: false, injectable: true }, entry),
    false,
    'no turn runs in that conversation',
  )
  assert.equal(
    offersSendNow({ turnRunning: true, injectable: true }, { promoting: true }),
    false,
    'already handed over',
  )
})

test('after an error nothing is sent: the texts return in typed order, a blank line between, attachments once each, an existing draft last', () => {
  const shared = { path: '/x/shared.png', id: 's' }
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'first', [shared, { path: '/x/one.txt' }])
  state = add(state, 'a', 'second', [shared, { path: '/x/two.txt' }])
  state = add(state, 'b', 'other conversation')

  const after = turnEnded(state, 'a', 'error', {
    isOpen: true,
    draft: { text: 'half typed', attachments: [{ path: '/x/draft.md' }] },
  })

  assert.equal(after.kind, 'return')
  if (after.kind !== 'return') return
  assert.equal(after.draft.text, 'first\n\nsecond\n\nhalf typed')
  assert.deepEqual(
    after.draft.attachments.map((a) => a.path),
    ['/x/shared.png', '/x/one.txt', '/x/two.txt', '/x/draft.md'],
    'each attached once, theirs before the draft’s',
  )
  assert.deepEqual(texts(after.state, 'a'), [], 'the entries left the queue')
  assert.deepEqual(texts(after.state, 'b'), ['other conversation'])
})

test('after an error in a conversation that is not open the texts wait with it until it is opened', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, 'a', 'one', [{ path: '/x/one.txt' }])
  state = add(state, 'a', 'two')

  const after = turnEnded(state, 'a', 'error', { isOpen: false, draft: none })
  assert.equal(after.kind, 'none')
  assert.deepEqual(texts(after.state, 'a'), [])

  // Opening another conversation puts nothing in the field.
  assert.equal(release(after.state, 'b', none).draft, null)

  const opened = release(after.state, 'a', {
    text: 'draft there',
    attachments: [],
  })
  assert.equal(opened.draft?.text, 'one\n\ntwo\n\ndraft there')
  assert.deepEqual(
    opened.draft?.attachments.map((a) => a.path),
    ['/x/one.txt'],
  )
  assert.equal(release(opened.state, 'a', none).draft, null, 'released once')
})

test('texts held for a conversation by two errors keep their order', () => {
  let state = add(emptyQueue<Attachment>(), 'a', 'early')
  state = turnEnded(state, 'a', 'error', { isOpen: false, draft: none }).state
  state = add(state, 'a', 'late')
  state = turnEnded(state, 'a', 'error', { isOpen: false, draft: none }).state

  assert.equal(release(state, 'a', none).draft?.text, 'early\n\nlate')
})

test('what was queued while the first turn of a new conversation was set up belongs to it once it has an id', () => {
  let state = emptyQueue<Attachment>()
  state = add(state, NEW_CONVERSATION, 'typed during setup')
  state = add(state, 'other', 'elsewhere')

  state = adopt(state, 'fresh')

  assert.deepEqual(texts(state, 'fresh'), ['typed during setup'])
  assert.deepEqual(texts(state, NEW_CONVERSATION), [])
  assert.deepEqual(texts(state, 'other'), ['elsewhere'])
})

test('mergeDrafts drops blank texts and keeps attachments in order without repeats', () => {
  const merged = mergeDrafts(
    [
      { text: ' one ', attachments: [{ path: 'p1' }] },
      { text: '', attachments: [{ path: 'p1' }, { path: 'p2' }] },
    ],
    { text: '  ', attachments: [{ path: 'p2' }, { path: 'p3' }] },
  )
  assert.equal(merged.text, 'one')
  assert.deepEqual(
    merged.attachments.map((a) => a.path),
    ['p1', 'p2', 'p3'],
  )
})

test('the idempotency key an entry got when it was made is the key it goes out with', () => {
  const state = add(emptyQueue<Attachment>(), 'a', 'keyed', [], 'made-once')
  const after = turnEnded(state, 'a', 'complete', { isOpen: true, draft: none })
  assert.equal(after.kind === 'send' && after.entry.key, 'made-once')
})
