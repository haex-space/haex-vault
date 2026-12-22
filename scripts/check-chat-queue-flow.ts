// Run with `node --test scripts/check-chat-queue-flow.ts`. Spec 072 US9 (T163, T164, T166-T168): the
// message queue in the real page. Replays the page and its composables through the harness in
// `scripts/lib/chat-state-harness.ts` with Tauri replaced at the IPC boundary: Enter while a turn runs,
// Ctrl+Enter and "Jetzt senden", the first entry going out when a turn ends (a stop included), the
// texts returning after an error, and a conversation that is not open. The rules themselves are
// replayed on their own in `scripts/check-chat-queue.ts`.
//
// Maintainability exception (spaex 500-LoC rule): 31 replays of the message queue in the real page
// (spec 072 US9). Every queue rule got its own case, and all of them share the setup `chat`,
// `startTurn`, `typeAndSend` and `queued`. Split plan: move that setup to
// `scripts/lib/chat-queue-flow.ts`; keep Enter, turn end, stop and error here; move the marked
// entries (Ctrl+Enter, "Jetzt senden", the X and withdrawals) to `check-chat-queue-mark.ts`, and
// conversations that are not open, deleted or reported twice (with
// `queuedTurnOfClosedConversation`) to `check-chat-queue-other.ts`; add both to `check:chat-state`.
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
    /** `chat_withdraw_injection` answers only when this resolves (the turn ends meanwhile). */
    holdWithdrawal?: Promise<void>
    /** The first send waits for this before the host answers (a new conversation being set up). */
    holdFirstSend?: Promise<void>
    /** The second send waits for this before the host answers (a queued entry going out). */
    holdSecondSend?: Promise<void>
    /** What the host lists for a conversation. */
    listMessages?: (threadId: string) => unknown[]
  } = {},
) {
  const sends: SendRequest[] = []
  const injections: InjectRequest[] = []
  const withdrawn: string[] = []
  const aborted: (string | null | undefined)[] = []
  const deleted: string[] = []
  const turns: Record<string, number> = {}
  const overrides = {
    sendMessageAsync: async (request: SendRequest) => {
      sends.push(request)
      if (sends.length === 1) await options.holdFirstSend
      if (sends.length === 2) await options.holdSecondSend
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
      await options.holdWithdrawal
      return options.withdrawn ?? true
    },
    abortAsync: async (threadId?: string | null) => {
      aborted.push(threadId)
    },
    deleteThreadAsync: async (threadId: string) => {
      deleted.push(threadId)
    },
    ...(options.listMessages
      ? {
          listMessagesAsync: async (threadId: string) =>
            options.listMessages?.(threadId),
        }
      : {}),
  }
  return {
    state: createChatState(overrides),
    sends,
    injections,
    withdrawn,
    aborted,
    deleted,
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

test('a chip whose withdrawal is still being asked is not sent when the turn ends meanwhile', async () => {
  let answer = () => {}
  const held = new Promise<void>((resolve) => {
    answer = resolve
  })
  const { state, sends, withdrawn } = chat({ holdWithdrawal: held })
  await startTurn(state)
  state.input.value = 'handed over, then removed'
  await state.queue.ctrlEnter(() => state.send())
  const key = state.queue.chips.value[0]?.key

  const removal = state.queue.withdrawEntry(key)
  await flush()
  assert.deepEqual(withdrawn, [key], 'the host is being asked')
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(sends.length, 1, 'the removed message is not sent as a turn')

  answer()
  await removal
  await flush()
  assert.deepEqual(queued(state), [])
  assert.equal(sends.length, 1)
})

test('a withdrawal the turn refuses because it took the message keeps the chip until the turn reports it', async () => {
  let answer = () => {}
  const held = new Promise<void>((resolve) => {
    answer = resolve
  })
  const { state, sends } = chat({ withdrawn: false, holdWithdrawal: held })
  await startTurn(state)
  state.input.value = 'taken meanwhile'
  await state.queue.ctrlEnter(() => state.send())
  const key = state.queue.chips.value[0]?.key

  const removal = state.queue.withdrawEntry(key)
  await flush()
  answer()
  await removal

  assert.deepEqual(queued(state), ['taken meanwhile'])
  state.handleMessageInjected({
    threadId: 'a',
    userMessageId: 'user-taken',
    idempotencyKey: key,
    excludedAttachments: [],
  })
  assert.deepEqual(queued(state), [])
  assert.equal(sends.length, 1, 'it was stored by the turn, not sent again')
})

test('deleting a conversation stops its turn without sending the next queued message, and discards the queue', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'queued behind')
  const thread = { id: 'a', title: 'a' }

  state.queue.suspend('a')
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'cancelled',
  })
  await flush()
  assert.equal(
    sends.length,
    1,
    'nothing starts in the conversation being deleted',
  )

  state.queue.discard(thread.id)
  assert.deepEqual(queued(state), [])
  await flush()
  assert.equal(sends.length, 1)
})

test('a deletion that fails lets the queue go on with the turn end that came meanwhile', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'queued behind')

  state.queue.suspend('a')
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'cancelled',
  })
  await flush()
  assert.equal(sends.length, 1)

  state.queue.resume('a')
  await flush()
  assert.equal(sends[1]?.content, 'queued behind')
})

test('confirming a deletion suspends the queue first and discards it once the conversation is deleted', async () => {
  const { state, sends, deleted } = chat()
  await startTurn(state)
  await typeAndSend(state, 'never sent')
  state.deleteCandidate.value = { id: 'a', title: 'a' }

  const confirming = state.confirmDelete()
  await flush()
  // The stop of the deletion ends the turn; the queue must not start another one in `a`.
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'cancelled',
  })
  await confirming
  await flush()

  assert.deepEqual(deleted, ['a'])
  assert.equal(sends.length, 1, 'no turn started in the deleted conversation')
  assert.deepEqual(queued(state), [])
})

test('the end of a queued turn that is reported twice acts once', async () => {
  const { state, sends } = chat()
  await startTurn(state)
  await typeAndSend(state, 'for a')
  await typeAndSend(state, 'second')
  await typeAndSend(state, 'third')
  await state.selectThread('b')
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(sends[1]?.content, 'for a')

  const first = state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-2',
    finishReason: 'complete',
  })
  const second = state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-2',
    finishReason: 'complete',
  })
  await Promise.all([first, second])
  await flush()

  assert.equal(sends.length, 3, 'one more entry went out, not two')
  assert.equal(sends[2]?.content, 'second')
  assert.deepEqual(
    state.queue.state.value.entries.map(
      (entry: { text: string }) => entry.text,
    ),
    ['third'],
    'the next one waits for the turn that is running now',
  )
})

/** Starts `a`, queues one entry, opens `b` and ends the turn of `a`, so the entry goes out into the
 * conversation that is not open; the host answers it only when `answer` is called. */
async function queuedTurnOfClosedConversation(
  options: Parameters<typeof chat>[0] = {},
) {
  let answer = () => {}
  const held = new Promise<void>((resolve) => {
    answer = resolve
  })
  const harness = chat({ holdSecondSend: held, ...options })
  const { state } = harness
  await startTurn(state)
  await typeAndSend(state, 'for a')
  await state.selectThread('b')
  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a-1',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(harness.sends.length, 2, 'the entry is being sent into a')
  return { ...harness, answer }
}

test("a queued turn of a conversation opened while the host answers shows as that conversation's running turn", async () => {
  const { state, answer } = await queuedTurnOfClosedConversation()

  await state.selectThread('a')
  answer()
  await flush()

  assert.equal(state.activeThreadId.value, 'a')
  assert.equal(state.streamingMessageId.value, 'answer-a-2')
  assert.equal(state.busy.value, true, 'the open conversation shows its turn')
  assert.equal(state.streams.isParked('a'), false)
})

test('a queued turn of a conversation opened while the host answers is restored even when the message list fails', async () => {
  let failing = false
  const { state, answer } = await queuedTurnOfClosedConversation({
    listMessages: () => {
      if (failing) throw new Error('list failed')
      return []
    },
  })

  await state.selectThread('a')
  failing = true
  answer()
  await flush()

  assert.equal(state.streamingMessageId.value, 'answer-a-2')
  assert.equal(state.busy.value, true, 'the open conversation shows its turn')
  assert.equal(state.streams.isParked('a'), false)
})

test('a queued turn that is still generating gets a placeholder its tokens land in', async () => {
  const { state, answer } = await queuedTurnOfClosedConversation({
    listMessages: () => [
      {
        id: 'user-a-2',
        threadId: 'a',
        role: 'user',
        content: 'for a',
        finishReason: 'complete',
      },
    ],
  })
  answer()
  await flush()

  state.handleToken({ messageId: 'answer-a-2', delta: 'Hel', reasoning: null })
  state.handleToken({ messageId: 'answer-a-2', delta: 'lo', reasoning: null })

  const list = state.messagesByThread.value.a as {
    id: string
    role: string
    content: string
  }[]
  assert.equal(list.find((m) => m.id === 'answer-a-2')?.content, 'Hello')
})

test('what a queued turn streamed before the host answered is replayed and not kept', async () => {
  const { state, answer } = await queuedTurnOfClosedConversation({
    listMessages: () => [],
  })
  // The turn's first deltas arrive before `send_message` has answered.
  state.handleToken({
    messageId: 'answer-a-2',
    delta: 'early ',
    reasoning: 'thinking',
  })
  assert.ok(state.pendingStreamEvents.has('answer-a-2'))

  answer()
  await flush()
  state.handleToken({ messageId: 'answer-a-2', delta: 'late', reasoning: null })

  assert.equal(state.pendingStreamEvents.has('answer-a-2'), false)
  const list = state.messagesByThread.value.a as {
    id: string
    content: string
  }[]
  assert.equal(list.find((m) => m.id === 'answer-a-2')?.content, 'early late')
  assert.equal(state.reasoningByMessage.value['answer-a-2'], 'thinking')
})

test('an injection report for a message this window does not hold changes nothing', async () => {
  const { state } = chat()
  await startTurn(state)
  const before = [...(state.messagesByThread.value.a as unknown[])]

  state.handleMessageInjected({
    threadId: 'a',
    userMessageId: 'user-elsewhere',
    idempotencyKey: 'a-key-of-another-window',
    excludedAttachments: ['x.bin'],
  })

  assert.deepEqual(state.messagesByThread.value.a, before)
  assert.equal(state.toasts.length, 0, "no toast for another window's file")
})
