// Part of `pnpm check:chat-state`: what happens around a send that the host has not answered yet
// (cancel, another conversation opened meanwhile, attachments left out) and a session whose
// messages cannot be read. Replays the real page through `scripts/lib/chat-state-harness.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createChatState, flush } from './lib/chat-state-harness.ts'

interface SendRequest {
  threadId?: string | null
  content: string
}

function answer(request: SendRequest, excludedAttachments: string[] = []) {
  const thread = request.threadId ?? 'new'
  return {
    threadId: thread,
    userMessageId: `user-${thread}`,
    assistantMessageId: `answer-${thread}`,
    excludedAttachments,
  }
}

/** A chat whose session model of conversation `a` loads only when `finishLoad` is called. */
function slowLoadInA() {
  let finishLoad!: () => void
  const load = new Promise<void>((resolve) => {
    finishLoad = resolve
  })
  const sends: SendRequest[] = []
  const aborted: unknown[][] = []
  const state = createChatState({
    useSessionModelAsync: (threadId: string | null) =>
      threadId === 'a' ? load : Promise.resolve(),
    sendMessageAsync: async (request: SendRequest) => {
      sends.push(request)
      return answer(request)
    },
    abortAsync: async (...args: unknown[]) => {
      aborted.push(args)
    },
  })
  return { state, sends, aborted, finishLoad }
}

async function sendingInA() {
  const chat = slowLoadInA()
  await chat.state.selectThread('a')
  chat.state.input.value = 'for a'
  chat.state.attachments.value = [{ path: '/tmp/f', name: 'f' }]
  const sending = chat.state.send()
  await flush()
  return { ...chat, sending }
}

test('cancel while the model loads puts text and attachments back', async () => {
  const { state, sends, finishLoad, sending } = await sendingInA()

  await state.abort()
  finishLoad()
  await sending

  assert.equal(sends.length, 0)
  assert.equal(state.input.value, 'for a')
  assert.deepEqual(
    state.attachments.value.map((a: { path: string }) => a.path),
    ['/tmp/f'],
  )
  assert.equal(state.busy.value, false)
})

test('a message queued during the cancelled setup comes back too, after the cancelled one', async () => {
  const { state, finishLoad, sending } = await sendingInA()
  state.input.value = 'queued behind it'
  await state.send()

  await state.abort()
  finishLoad()
  await sending

  assert.equal(state.input.value, 'for a\n\nqueued behind it')
  assert.deepEqual(state.queue.chips.value, [])
})

test('another conversation is idle while a send is set up, and its message goes out', async () => {
  const { state, sends, finishLoad, sending } = await sendingInA()

  await state.selectThread('b')
  assert.equal(state.busy.value, false)
  state.input.value = 'for b'
  await state.send()

  assert.deepEqual(
    sends.map((s) => s.content),
    ['for b'],
  )
  assert.deepEqual(state.queue.chips.value, [])
  finishLoad()
  await sending
  assert.deepEqual(
    sends.map((s) => s.content),
    ['for b', 'for a'],
    'the send in b did not cancel the one still being set up',
  )
  assert.ok(state.streams.isParked('a'))
  assert.equal(state.streamingThreadId.value, 'b')
})

test('the open turn ends while another conversation’s send is set up', async () => {
  const { state, finishLoad, sending } = await sendingInA()
  await state.selectThread('b')
  state.input.value = 'for b'
  await state.send()

  await state.handleTurnComplete({
    threadId: 'b',
    assistantMessageId: 'answer-b',
    finishReason: 'complete',
  })

  assert.equal(state.busy.value, false)
  assert.equal(state.streamingMessageId.value, null)
  finishLoad()
  await sending
})

test('opening the conversation being set up again shows it busy', async () => {
  const { state, finishLoad, sending } = await sendingInA()
  await state.selectThread('b')
  await state.selectThread('a')
  assert.equal(state.busy.value, true)
  finishLoad()
  await sending
  assert.equal(state.streamingThreadId.value, 'a')
})

test('deleting the conversation being set up cancels its send', async () => {
  const { state, sends, finishLoad, sending } = await sendingInA()
  await state.selectThread('b')
  state.requestDelete({ id: 'a' })

  await state.confirmDelete()
  finishLoad()
  await sending

  assert.equal(sends.length, 0)
  assert.equal(state.deleteError.value, null)
  assert.equal(state.deleteCandidate.value, null)
})

test('attachments the host left out are reported', async () => {
  const state = createChatState({
    sendMessageAsync: async (request: SendRequest) =>
      answer(request, ['gone.pdf']),
  })
  state.input.value = 'with a file'
  await state.send()
  assert.equal(state.toasts.length, 1)
})

test('attachments left out of a queued message of a closed conversation are reported', async () => {
  let sends = 0
  const state = createChatState({
    sendMessageAsync: async (request: SendRequest) =>
      answer(request, ++sends === 2 ? ['gone.pdf'] : []),
  })
  await state.selectThread('a')
  state.input.value = 'first'
  await state.send()
  state.input.value = 'queued'
  await state.send()
  await state.selectThread('b')

  await state.handleTurnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a',
    finishReason: 'complete',
  })
  await flush()

  assert.equal(sends, 2)
  assert.equal(state.toasts.length, 1)
})

test('a session whose messages cannot be read says so and is read again next time', async () => {
  let fails = true
  const state = createChatState({
    listMessagesAsync: async () => {
      if (fails) throw new Error('database error')
      return []
    },
  })

  await state.selectThread('b')

  assert.equal(state.toasts.length, 1)
  assert.equal(state.messagesByThread.value['b'], undefined)
  fails = false
  await state.selectThread('b')
  assert.deepEqual(state.messagesByThread.value['b'], [])
})

test('a message queued in a new conversation stays there when another one is sent to', async () => {
  let answerNew!: () => void
  const waiting = new Promise<void>((resolve) => {
    answerNew = resolve
  })
  const state = createChatState({
    sendMessageAsync: async (request: SendRequest) => {
      if (!request.threadId) await waiting
      return answer(request)
    },
  })
  state.input.value = 'first'
  const sending = state.send()
  await flush()
  state.input.value = 'queued behind it'
  await state.send()

  await state.selectThread('b')
  state.input.value = 'for b'
  await state.send()
  assert.deepEqual(state.queue.chips.value, [], 'not a message of b')

  answerNew()
  await sending
  await state.selectThread('new')
  assert.deepEqual(
    state.queue.chips.value.map((c: { text: string }) => c.text),
    ['queued behind it'],
  )
})

test('each conversation retries its own failed message', async () => {
  let fails = true
  const refuse: Record<string, () => void> = {}
  const sends: string[] = []
  const state = createChatState({
    sendMessageAsync: async (request: SendRequest) => {
      sends.push(request.content)
      if (fails)
        await new Promise((_, reject) => {
          refuse[request.threadId as string] = () => reject(new Error('gone'))
        })
      return answer(request)
    },
  })
  await state.selectThread('a')
  state.input.value = 'for a'
  const inA = state.send()
  await flush()
  await state.selectThread('b')
  state.input.value = 'for b'
  const inB = state.send()
  await flush()
  refuse.b!()
  await inB
  refuse.a!()
  await inA

  fails = false
  assert.equal(state.canRetrySend.value, true)
  await state.send(true)
  await state.selectThread('a')
  assert.notEqual(state.lastError.value, null)
  await state.send(true)

  assert.deepEqual(sends, ['for a', 'for b', 'for b', 'for a'])
  assert.equal(state.canRetrySend.value, false)
})
