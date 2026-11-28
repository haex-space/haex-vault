// Run with `node --test scripts/check-chat-queue-flow.ts`. Spec 072 US9 (T163, T164, T166-T168): the
// message queue in the real page. Replays the page and its composables through the harness in
// `scripts/lib/chat-state-harness.ts` with Tauri replaced at the IPC boundary: Enter while a turn runs,
// Ctrl+Enter and "Jetzt senden", the first entry going out when a turn ends (a stop included), the
// texts returning after an error, and a conversation that is not open. The rules themselves are
// replayed on their own in `scripts/check-chat-queue.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createChatState, flush } from './lib/chat-state-harness.ts'

interface SendRequest {
  threadId?: string | null
  content: string
  idempotencyKey?: string
  attachments?: { path: string }[]
}

interface InjectRequest {
  threadId: string
  text: string
  idempotencyKey: string
  attachments: { path: string }[]
}

type State = ReturnType<typeof createChatState>

/** A chat whose sends go to the conversation they name (a new one starts `a`), each turn with its own
 * answer id (`answer-a-1`, `answer-a-2`, ...), recording every send and every injection. */
function chat(
  options: {
    injection?: 'takenIn' | 'noRunningTurn'
    /** What `chat_withdraw_injection` answers: `false` when the turn took the message already. */
    withdrawn?: boolean
    /** The first send waits for this before the host answers (a new conversation being set up). */
    holdFirstSend?: Promise<void>
  } = {},
) {
  const sends: SendRequest[] = []
  const injections: InjectRequest[] = []
  const withdrawn: string[] = []
  const aborted: (string | null | undefined)[] = []
  const turns: Record<string, number> = {}
  const overrides = {
    sendMessageAsync: async (request: SendRequest) => {
      sends.push(request)
      if (sends.length === 1) await options.holdFirstSend
      const thread = request.threadId === 'b' ? 'b' : 'a'
      turns[thread] = (turns[thread] ?? 0) + 1
      return {
        threadId: thread,
        userMessageId: `user-${thread}-${turns[thread]}`,
        assistantMessageId: `answer-${thread}-${turns[thread]}`,
      }
    },
    injectMessageAsync: async (request: InjectRequest) => {
      injections.push(request)
      return { outcome: options.injection ?? 'takenIn' }
    },
    withdrawInjectionAsync: async (key: string) => {
      withdrawn.push(key)
      return options.withdrawn ?? true
    },
    abortAsync: async (threadId?: string | null) => {
      aborted.push(threadId)
    },
  }
  return {
    state: createChatState(overrides),
    sends,
    injections,
    withdrawn,
    aborted,
  }
}

/** Starts a turn in conversation `a` with `first`; the window is busy afterwards. */
async function startTurn(state: State, first = 'first') {
  state.input.value = first
  await state.send()
  assert.equal(state.busy.value, true)
  assert.equal(state.streamingMessageId.value, 'answer-a-1')
}

async function typeAndSend(state: State, text: string) {
  state.input.value = text
  await state.send()
}

const queued = (state: State) =>
  state.queue.chips.value.map((entry: { text: string }) => entry.text)

test('Enter while a turn runs queues the message instead of sending it', async () => {
  const { state, sends } = chat()
  await startTurn(state)

  await typeAndSend(state, 'while it works')

  assert.equal(sends.length, 1, 'only the first message was sent')
  assert.equal(state.input.value, '', 'the field is empty again')
  assert.deepEqual(queued(state), ['while it works'])
  assert.equal(state.busy.value, true, 'the turn is untouched')
})

test('Enter without a running turn sends as before', async () => {
  const { state, sends } = chat()
  await typeAndSend(state, 'plain')
  assert.equal(sends.length, 1)
  assert.deepEqual(queued(state), [])
})

test('the first queued message goes out as a new turn when the turn ends, the next one after that', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'q1')
  await typeAndSend(state, 'q2')
  state.input.value = 'a draft typed meanwhile'

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()

  assert.equal(sends.length, 2)
  assert.equal(sends[1]?.content, 'q1')
  assert.equal(sends[1]?.threadId, 'a')
  assert.equal(
    state.input.value,
    'a draft typed meanwhile',
    'the field is not touched',
  )
  assert.deepEqual(queued(state), ['q2'])

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-2',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(sends[2]?.content, 'q2')
  assert.deepEqual(queued(state), [])
})

test('an entry goes out with the key it got when it was queued', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'keyed')
  const key = state.queue.chips.value[0]?.key

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()

  assert.ok(key)
  assert.equal(sends[1]?.idempotencyKey, key)
})

test('a stop interrupts only the turn: the queue stays and its first entry goes out afterwards', async () => {
  const { state, sends, aborted } = chat()
  await startTurn(state)
  await typeAndSend(state, 'after the stop')

  await state.abort()
  assert.deepEqual(aborted, ['a'])
  assert.deepEqual(
    queued(state),
    ['after the stop'],
    'the stop left the queue alone',
  )

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'cancelled',
  })
  await flush()
  assert.equal(sends[1]?.content, 'after the stop')
  assert.deepEqual(queued(state), [])
})

test('a turn that ends with an error sends nothing and returns the texts to the field', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'one')
  await typeAndSend(state, 'two')
  state.input.value = 'half typed'

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'error',
  })
  await flush()

  assert.equal(sends.length, 1, 'nothing was sent')
  assert.equal(state.input.value, 'one\n\ntwo\n\nhalf typed')
  assert.deepEqual(queued(state), [])
})

test('the attachments of queued messages come back too, once each', async () => {
  const { state } = chat()
  await startTurn(state)
  const file = (id: string, path: string) => ({
    id,
    path,
    info: { name: path, kind: 'text', usable: true },
  })
  state.attachments.value = [file('1', '/x/a.txt'), file('2', '/x/b.txt')]
  await typeAndSend(state, 'with files')
  state.attachments.value = [file('3', '/x/a.txt')]
  await typeAndSend(state, 'again the same file')

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'error',
  })
  await flush()

  assert.deepEqual(
    state.attachments.value.map((a: { path: string }) => a.path),
    ['/x/a.txt', '/x/b.txt'],
  )
})

test('Ctrl+Enter hands the message to the running turn and marks the chip until it is stored', async () => {
  const { state, injections, sends } = chat()
  await startTurn(state)
  state.input.value = 'and the second page too'

  await state.queue.ctrlEnter(() => state.send())

  assert.equal(injections.length, 1)
  assert.equal(injections[0]?.threadId, 'a')
  assert.equal(injections[0]?.text, 'and the second page too')
  assert.equal(sends.length, 1, 'no new turn is started')
  const [chip] = state.queue.chips.value
  assert.equal(chip?.promoting, true)
  assert.equal(chip?.key, injections[0]?.idempotencyKey)
  assert.equal(state.input.value, '')
})

test('the turn reporting the message stored removes the chip and shows the message before the answer', async () => {
  const { state, injections } = chat()
  await startTurn(state)
  state.input.value = 'injected text'
  await state.queue.ctrlEnter(() => state.send())

  state.handleMessageInjected({
    threadId: 'a',
    userMessageId: 'user-injected',
    idempotencyKey: injections[0]?.idempotencyKey as string,
    excludedAttachments: [],
  })

  assert.deepEqual(queued(state), [])
  const list = state.messagesByThread.value.a as {
    id: string
    content: string
  }[]
  const ids = list.map((m) => m.id)
  assert.ok(ids.includes('user-injected'))
  assert.ok(
    ids.indexOf('user-injected') < ids.indexOf('answer-a-1'),
    'before the answer being written',
  )
  assert.equal(
    list.find((m) => m.id === 'user-injected')?.content,
    'injected text',
  )
})

test('where the host answers no running turn the entry stays an ordinary queue entry', async () => {
  const { state, sends } = chat({ injection: 'noRunningTurn' })
  await startTurn(state)
  state.input.value = 'too late'

  await state.queue.ctrlEnter(() => state.send())

  assert.equal(state.queue.chips.value[0]?.promoting, false)
  assert.deepEqual(queued(state), ['too late'])
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(sends[1]?.content, 'too late', 'it goes out as the next turn')
})

test('a turn ending without taking a marked entry sends it as the next turn in its place', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'queued first')
  state.input.value = 'handed over'
  await state.queue.ctrlEnter(() => state.send())
  assert.equal(state.queue.chips.value[1]?.promoting, true)

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()

  assert.equal(sends[1]?.content, 'queued first')
  assert.deepEqual(queued(state), ['handed over'])
  assert.equal(state.queue.chips.value[0]?.promoting, false, 'the mark is gone')
})

test('"Jetzt senden" promotes a queued chip with the key it already has', async () => {
  const { state, injections } = chat()
  await startTurn(state)
  await typeAndSend(state, 'queued with Enter')
  const key = state.queue.chips.value[0]?.key

  await state.queue.promote(key)

  assert.equal(injections[0]?.idempotencyKey, key)
  assert.equal(state.queue.chips.value[0]?.promoting, true)
})

test('for a delegate Ctrl+Enter acts as Enter and "Jetzt senden" is not offered', async () => {
  const { state, injections } = chat()
  await startTurn(state)
  state.activeModel.value = { ...state.activeModel.value, injectable: false }
  assert.equal(state.queue.injectionOffered.value, false)
  state.input.value = 'queued, not injected'

  await state.queue.ctrlEnter(() => state.send())

  assert.deepEqual(injections, [])
  assert.deepEqual(queued(state), ['queued, not injected'])
  await state.queue.promote(state.queue.chips.value[0]?.key)
  assert.deepEqual(injections, [], 'promotion does nothing either')
})

test('the X removes a queued chip; a marked one is taken back from the turn first', async () => {
  const { state, withdrawn } = chat()
  await startTurn(state)
  await typeAndSend(state, 'plain')
  state.input.value = 'handed over'
  await state.queue.ctrlEnter(() => state.send())
  const [plain, marked] = state.queue.chips.value

  await state.queue.withdrawEntry(plain.key)
  assert.deepEqual(withdrawn, [], 'a queued entry was never handed over')
  await state.queue.withdrawEntry(marked.key)

  assert.deepEqual(withdrawn, [marked.key])
  assert.deepEqual(queued(state), [])
})

test('a marked chip the turn already took stays until the turn reports it', async () => {
  const { state, withdrawn } = chat({ withdrawn: false })
  await startTurn(state)
  state.input.value = 'taken'
  await state.queue.ctrlEnter(() => state.send())
  const key = state.queue.chips.value[0]?.key

  await state.queue.withdrawEntry(key)

  assert.deepEqual(withdrawn, [key], 'the turn was asked')
  assert.deepEqual(
    queued(state),
    ['taken'],
    'it took the message: the chip stays',
  )
  state.handleMessageInjected({
    threadId: 'a',
    userMessageId: 'user-taken',
    idempotencyKey: key,
    excludedAttachments: [],
  })
  assert.deepEqual(queued(state), [])
})

test('the eleventh queued message is refused with a toast and the field keeps its text', async () => {
  const { state } = chat()
  await startTurn(state)
  for (let n = 0; n < 10; n++) await typeAndSend(state, `m${n}`)

  await typeAndSend(state, 'one too many')

  assert.equal(state.queue.chips.value.length, 10)
  assert.equal(state.input.value, 'one too many')
  assert.equal(state.toasts.length, 1)
})

test('what is queued while the first turn of a new conversation is set up belongs to it afterwards', async () => {
  let release = () => {}
  const held = new Promise<void>((resolve) => {
    release = resolve
  })
  const { state, sends } = chat({ holdFirstSend: held })
  // The conversation has no id until the host answers the first send.
  const first = typeAndSend(state, 'first of a new conversation')
  await flush()
  assert.equal(state.busy.value, true)
  assert.equal(state.activeThreadId.value, null)

  await typeAndSend(state, 'typed during setup')
  assert.equal(sends.length, 1)
  assert.equal(state.queue.chips.value[0]?.text, 'typed during setup')

  release()
  await first
  await flush()
  assert.equal(state.activeThreadId.value, 'a')
  assert.deepEqual(queued(state), ['typed during setup'])
  assert.equal(state.queue.chips.value[0]?.threadId, 'a')
})

test('a conversation that is not open sends its first entry into itself when its turn ends', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'for a')
  await state.selectThread('b')
  assert.deepEqual(queued(state), [], 'the chips of a show only in a')

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()

  assert.equal(sends.length, 2)
  assert.equal(sends[1]?.threadId, 'a')
  assert.equal(sends[1]?.content, 'for a')
  assert.equal(
    state.activeThreadId.value,
    'b',
    'the open conversation stays open',
  )
  assert.equal(state.busy.value, false, 'and its state is untouched')
  assert.ok(state.streams.isParked('a'), 'the new turn of a runs parked')
})

test('texts of a conversation that is not open return when it is opened after an error', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'lost? no')
  await state.selectThread('b')

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'error',
  })
  await flush()
  assert.equal(sends.length, 1, 'nothing was sent')
  assert.equal(state.input.value, '', 'the field of b is not touched')

  await state.selectThread('a')
  await flush()
  assert.equal(state.input.value, 'lost? no')
})

test('closing the window discards the queue', async () => {
  const { state, sends } = chat()
  await state.mount()
  await startTurn(state)
  await typeAndSend(state, 'never sent')

  await state.unmount()

  assert.deepEqual(queued(state), [])
  assert.equal(sends.length, 1)
})
