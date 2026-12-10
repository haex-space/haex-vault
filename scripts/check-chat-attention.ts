// Run with `node scripts/check-chat-attention.ts`. Spec 015 R12: the tab's attention mark stays
// while one of its conversations waits on the person. Every chat window hears every turn of the
// process end, so the end of another conversation's turn must not clear it. Replays the real page
// through the harness in `scripts/lib/chat-state-harness.ts`.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { createChatState, flush } from './lib/chat-state-harness.ts'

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
