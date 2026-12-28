import type { Ref } from 'vue'
import type { Message, useChat } from '~/composables/useChat'
import type { useChatTranscript } from '~/composables/useChatTranscript'
import type { useChatStreams } from '~/composables/useChatStreams'
import type { useMessageQueue } from '~/composables/useMessageQueue'
import type { ComposerAttachment } from '~/components/chat/ComposerAttachments.vue'
import type { QueueEntry } from '~/lib/chat/messageQueue'
import { messageRow } from '~/lib/chat/messageRow'

/** Sends the message queue's entries (spec 072 US9), split from `useComposer`. */
export function useQueuedSend(deps: {
  chat: ReturnType<typeof useChat>
  chatTranscript: ReturnType<typeof useChatTranscript>
  queue: ReturnType<typeof useMessageQueue>
  streams: ReturnType<typeof useChatStreams>
  errString: (e: unknown) => string
  activeThreadId: Ref<string | null>
  messagesByThread: Ref<Record<string, Message[]>>
  streamingMessageId: Ref<string | null>
  streamingBuffer: Ref<string>
  reasoningByMessage: Ref<Record<string, string>>
  replayPendingStream: (messageId: string) => void
  /** `useComposer.send`, for an entry of the open conversation. */
  send: (entry: QueueEntry<ComposerAttachment>) => Promise<void>
}) {
  const {
    chat,
    chatTranscript,
    queue,
    streams,
    errString,
    activeThreadId,
    messagesByThread,
    streamingMessageId,
    streamingBuffer,
    reasoningByMessage,
    replayPendingStream,
  } = deps
  const { handleTurnComplete } = chatTranscript

  /** The keys of turns asked for in conversations that are not open and not yet answered. */
  const sendingKeys = new Set<string>()

  /**
   * Sends a queued message as an ordinary turn of its own conversation once that conversation's turn
   * has ended (spec 072 FR-094, T168). In another conversation than the open one the turn runs
   * parked, with that conversation's own model, so the open one's streaming refs stay untouched.
   */
  async function sendQueued(entry: QueueEntry<ComposerAttachment>) {
    if (entry.threadId === activeThreadId.value) {
      await deps.send(entry)
      return
    }
    let result
    sendingKeys.add(entry.key)
    try {
      result = await chat.sendMessageAsync({
        threadId: entry.threadId,
        content: entry.text,
        idempotencyKey: entry.key,
        reasoningOption: entry.effort,
        attachments: entry.attachments.map((a) => ({ path: a.path })),
      })
    } catch (e: unknown) {
      // No retry button for a conversation that is not open: its text waits in the field of its own.
      queue.giveBack(entry)
      chatTranscript.setThreadError(entry.threadId, errString(e))
      return
    } finally {
      sendingKeys.delete(entry.key)
    }
    queue.reportLeftOut(result.excludedAttachments)
    streams.registerParked(result.threadId, result.assistantMessageId)
    reasoningByMessage.value = {
      ...reasoningByMessage.value,
      [result.assistantMessageId]: '',
    }
    // What the turn sent before the host answered goes to its parked state, the placeholder's text.
    replayPendingStream(result.assistantMessageId)
    // Opened while the host answered: its turn is the open one's now, whatever the list request does.
    if (activeThreadId.value === result.threadId) {
      streams.restore(result.threadId)
    }
    try {
      const persisted = await chat.listMessagesAsync(result.threadId)
      const row = persisted.find((m) => m.id === result.assistantMessageId)
      // The host stores the assistant row at turn end: tokens need a placeholder to land in, as in `send`.
      messagesByThread.value[result.threadId] = row
        ? persisted
        : [
            ...persisted,
            messageRow({
              id: result.assistantMessageId,
              threadId: result.threadId,
              parentId: result.userMessageId,
              role: 'assistant',
              content:
                streams.parkedForMessage(result.assistantMessageId)?.buffer ??
                (streamingMessageId.value === result.assistantMessageId
                  ? streamingBuffer.value
                  : ''),
              modelId: null,
              finishReason: null,
            }),
          ]
      if (row?.finishReason) {
        await handleTurnComplete({
          threadId: result.threadId,
          assistantMessageId: result.assistantMessageId,
          finishReason: row.finishReason,
        })
      } else if (activeThreadId.value === result.threadId) {
        streams.restore(result.threadId) // opened while the list request ran
      }
    } catch (e: unknown) {
      chatTranscript.setThreadError(result.threadId, errString(e))
    }
  }
  queue.setSender(sendQueued)

  return { sendingKeys }
}
