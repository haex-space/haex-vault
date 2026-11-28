import type { Message } from '~/composables/useChat'

/**
 * A transcript row the window makes before the host has stored it: a message of the person, or the
 * placeholder an answer streams into. Everything a tool row or a token count would fill stays empty.
 */
export function messageRow(
  fields: Pick<
    Message,
    | 'id'
    | 'threadId'
    | 'parentId'
    | 'role'
    | 'content'
    | 'modelId'
    | 'finishReason'
  >,
): Message {
  return {
    promptTokens: null,
    completionTokens: null,
    createdAt: Date.now(),
    toolName: null,
    toolCallId: null,
    toolInput: null,
    toolIsError: null,
    toolSource: null,
    autonomyMode: null,
    ...fields,
  }
}
