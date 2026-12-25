// Run with `node scripts/check-chat-attention.ts`. Spec 015 R12: the tab's attention mark stays
// while one of its conversations waits on the person. Every chat window hears every turn of the
// process end, so the end of another conversation's turn must not clear it. Replays the real page
// through the harness in `scripts/lib/chat-state-harness.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { dropPrompt } from '../src/lib/chat/promptQueue.ts'
import {
  composablePath,
  createChatState,
  flush,
  runComposable,
} from './lib/chat-state-harness.ts'

test('the end of another conversation’s turn leaves the mark of a waiting approval', async () => {
  let turnComplete!: (e: {
    threadId: string
    assistantMessageId: string
    finishReason: string
  }) => unknown
  let permissionRequest!: (e: Record<string, unknown>) => unknown
  const attention: ('request' | 'clear')[] = []
  const state = createChatState(
    {
      sendMessageAsync: async () => ({
        threadId: 'a',
        userMessageId: 'user-a',
        assistantMessageId: 'answer-a',
      }),
      onTurnComplete: async (handler: typeof turnComplete) => {
        turnComplete = handler
        return () => {}
      },
      onToolPermissionRequest: async (handler: typeof permissionRequest) => {
        permissionRequest = handler
        return () => {}
      },
    },
    {},
    {},
    undefined,
    { attention },
  )
  await state.mount()
  state.input.value = 'one'
  await state.send()
  permissionRequest({
    requestId: 'r1',
    threadId: 'a',
    toolName: 'tool',
    toolInput: {},
    riskClass: 'Change',
    toolSource: 'mcp',
  })
  assert.deepEqual(attention, ['request'])

  await turnComplete({
    threadId: 'other',
    assistantMessageId: 'answer-other',
    finishReason: 'complete',
  })
  await flush()
  assert.equal(state.pendingPrompts.value.length, 1)
  assert.deepEqual(attention, ['request'])

  await turnComplete({
    threadId: 'a',
    assistantMessageId: 'answer-a',
    finishReason: 'cancelled',
  })
  await flush()
  assert.equal(state.pendingPrompts.value.length, 0)
  assert.deepEqual(attention, ['request', 'clear'])
})

test('an approval decided by voice leaves its queue, and the last one ends the waiting', () => {
  const prompt = (requestId: string) => ({
    kind: 'approval' as const,
    requestId,
    toolName: 'run_command',
    toolInput: {},
    riskClass: 'risky' as const,
  })
  const open = { value: [prompt('first'), prompt('second')] }
  const parked = new Map([['b', [prompt('parked')]]])
  const drop = (requestId: string) => dropPrompt(requestId, open, parked)
  assert.equal(drop('unknown'), false)
  assert.equal(drop('first'), false, 'others still wait')
  assert.deepEqual(
    open.value.map((p) => p.requestId),
    ['second'],
  )
  assert.equal(drop('second'), false, 'one is parked')
  assert.equal(drop('parked'), true)
  assert.equal(parked.size, 0)
  assert.equal(drop('parked'), false, 'only once')
})

test('a question answered by voice or in another window leaves its queue', async () => {
  const listeners = new Map<string, (e: { payload: unknown }) => void>()
  const { promptSubscriptions } = runComposable(
    composablePath('useChatChoices'),
    (specifier: string) => {
      if (specifier === '@tauri-apps/api/core') return {}
      if (specifier === '@tauri-apps/api/event')
        return {
          listen: async (
            event: string,
            handler: (e: { payload: unknown }) => void,
          ) => {
            listeners.set(event, handler)
            return () => {}
          },
        }
      return { dropPrompt }
    },
  )
  let cleared = 0
  const open = { value: [{ kind: 'choice', requestId: 'q1' }] }
  await Promise.all(
    promptSubscriptions(
      { onToolPermissionRequest: async () => () => {} },
      { requestAttention: () => {}, clearAttention: () => (cleared += 1) },
      { handleToolPermissionRequest() {}, handleChoiceRequest() {} },
      open,
      new Map(),
    ),
  )
  listeners.get('chat-choice-resolved')?.({ payload: { requestId: 'q1' } })
  assert.equal(open.value.length, 0)
  assert.equal(cleared, 1)
})
