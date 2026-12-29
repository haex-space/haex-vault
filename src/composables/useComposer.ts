import { computed, ref, type Ref } from 'vue'
import type {
  LoadedModelInfo,
  Message,
  SendMessageArgs,
  useChat,
} from '~/composables/useChat'
import type { PendingPrompt } from '~/lib/chat/prompts'
import type { useChatTranscript } from '~/composables/useChatTranscript'
import type { useChatStreams } from '~/composables/useChatStreams'
import type { ComposerAttachment } from '~/components/chat/ComposerAttachments.vue'
import type { useMessageQueue } from '~/composables/useMessageQueue'
import { useAgentActivity } from '~/composables/useAgentActivity'
import { useQueuedSend } from '~/composables/useQueuedSend'
import { NEW_CONVERSATION, type QueueEntry } from '~/lib/chat/messageQueue'
import { messageRow } from '~/lib/chat/messageRow'
import { appendTranscript } from '~/lib/chat/draft'

/**
 * Composer send/cancel/new-conversation flow — extracted from
 * `src/pages/chat/[instance].vue` (spec 015-workspace-shell, T006, plan
 * research R10). `input` and `turnSetupPending`
 * stay refs the page creates and shares with `useChatTranscript`/
 * `useThreadSidebar` (the same convention those two composables already
 * use for `messagesByThread`/`activeThreadId`/etc.) — this composable
 * receives them rather than creating them, so the three composables can
 * be built in any order without a new circular-dependency workaround.
 */
export function useComposer(
  chat: ReturnType<typeof useChat>,
  chatTranscript: ReturnType<typeof useChatTranscript>,
  refreshThreads: () => Promise<void>,
  scrollToBottom: (options?: { force?: boolean }) => Promise<void>,
  errString: (e: unknown) => string,
  resetTextarea: () => Promise<void>,
  input: Ref<string>,
  turnSetupPending: Ref<boolean>,
  lastError: Ref<string | null>,
  activeModel: Ref<LoadedModelInfo | null>,
  modelLoadPending: Ref<boolean>,
  isDelegateModel: Ref<boolean>,
  effortLevel: Ref<string | null>,
  sendDisabled: Ref<boolean>,
  activeThreadId: Ref<string | null>,
  messagesByThread: Ref<Record<string, Message[]>>,
  streamingMessageId: Ref<string | null>,
  streamingThreadId: Ref<string | null>,
  streamingBuffer: Ref<string>,
  reasoningByMessage: Ref<Record<string, string>>,
  retryingMessageId: Ref<string | null>,
  expandedReasoning: Ref<Set<string>>,
  attachments: Ref<ComposerAttachment[]>,
  pendingPrompts: Ref<PendingPrompt[]>,
  pendingPromptsByThread: Map<string, PendingPrompt[]>,
  streams: ReturnType<typeof useChatStreams>,
  queue: ReturnType<typeof useMessageQueue>,
) {
  const {
    activeAgentCount,
    lastAgentBatchSize,
    handleAgentActivity,
    resetAgentActivity,
  } = useAgentActivity(streamingMessageId)

  const {
    pendingStreamEvents,
    pendingToolEvents,
    pendingTurnCompletions,
    handleToken,
    handleComplete,
    handleError,
    handleToolCall,
    handleToolResult,
    handleTurnComplete,
  } = chatTranscript

  /** The send that failed in each conversation, for its retry; a new one's under `NEW_CONVERSATION`. */
  const failedSends = ref<Record<string, SendMessageArgs>>({})
  const keyOf = (threadId: string | null) => threadId ?? NEW_CONVERSATION
  const canRetrySend = computed(
    () => failedSends.value[keyOf(activeThreadId.value)] !== undefined,
  )
  function forgetFailed(key: string) {
    const { [key]: _, ...others } = failedSends.value
    failedSends.value = others
  }

  /**
   * Sends the current input and seeds local message placeholders for streaming. While a turn runs in
   * the open conversation, Enter queues the message instead (spec 072 FR-091). `entry` is a queued
   * message whose conversation's turn has ended: it is sent as it is, and the field and its
   * attachments stay as they are (T168).
   */
  async function send(
    retryPending = false,
    entry?: QueueEntry<ComposerAttachment>,
  ) {
    if (!retryPending && !entry && queue.canQueue.value) {
      queue.enqueueInput()
      return
    }
    const selectedThreadAtStart = activeThreadId.value
    const failedKey = keyOf(selectedThreadAtStart)
    const retry = retryPending ? failedSends.value[failedKey] : undefined
    const content = retry?.content ?? entry?.text ?? input.value.trim()
    // A queued message is not held back by the state of the field: it was accepted when it was typed,
    // and a send that cannot start fails into the retry path, never silently.
    if (!content || (sendDisabled.value && !entry)) return
    if (!retry && !entry) input.value = ''
    lastError.value = null
    const request =
      retry ??
      (entry
        ? {
            threadId: entry.threadId || null,
            content,
            idempotencyKey: entry.key,
            reasoningOption: entry.effort,
            attachments: entry.attachments.map((a) => ({ path: a.path })),
          }
        : {
            threadId: activeThreadId.value,
            content,
            idempotencyKey: crypto.randomUUID(),
            reasoningOption: effortLevel.value,
            attachments: attachments.value.map((a) => ({ path: a.path })),
          })
    chatTranscript.clearThreadError(failedKey)
    forgetFailed(failedKey)
    const sentAttachments = attachments.value
    if (!retry && !entry) attachments.value = []
    const setup = streams.beginSetup(
      selectedThreadAtStart,
      request.idempotencyKey as string,
      () => {
        if (retry) failedSends.value[failedKey] = retry
        else
          queue.giveBack(
            entry ?? {
              key: request.idempotencyKey as string,
              threadId: failedKey,
              text: content,
              attachments: sentAttachments,
              effort: request.reasoningOption ?? null,
            },
          )
      },
    )
    try {
      // A thread selection starts this load in the background. Await it again here so a fast
      // send cannot reserve the chat operation first and use the previously loaded model.
      await chat.useSessionModelAsync(request.threadId ?? null)
      if (setup.cancelled) return
      const sendModelId = activeModel.value?.modelId ?? null
      setup.invoked = true
      const result = await chat.sendMessageAsync(request)
      queue.reportLeftOut(result.excludedAttachments)
      // Messages queued while the first turn of a new conversation was set up belong to it now.
      if (!request.threadId) queue.adoptNew(result.threadId)
      if (retry) {
        // A replay returns the original IDs without emitting another turn.
        // Recover a completed answer when the initial invoke response was lost.
        const persisted = await chat.listMessagesAsync(result.threadId)
        messagesByThread.value[result.threadId] = persisted
        const completed = persisted.find(
          (message) => message.id === result.assistantMessageId,
        )
        if (completed?.finishReason) {
          streams.endSetup(setup, activeThreadId.value)
          pendingStreamEvents.delete(result.assistantMessageId)
          pendingTurnCompletions.delete(result.threadId)
          if (activeThreadId.value === selectedThreadAtStart) {
            activeThreadId.value = result.threadId
            streamingMessageId.value = result.assistantMessageId
            streamingThreadId.value = result.threadId
            await handleTurnComplete({
              threadId: result.threadId,
              assistantMessageId: result.assistantMessageId,
              finishReason: completed.finishReason,
            })
          } else {
            streams.park(result.threadId, result.assistantMessageId)
            streams.syncBusy(activeThreadId.value)
            await handleTurnComplete({
              threadId: result.threadId,
              assistantMessageId: result.assistantMessageId,
              finishReason: completed.finishReason,
            })
          }
          return
        }
      }
      const showInActiveConversation =
        activeThreadId.value === selectedThreadAtStart
      if (showInActiveConversation) activeThreadId.value = result.threadId
      const queuedApprovals = showInActiveConversation
        ? pendingPromptsByThread.get(result.threadId)
        : undefined
      if (queuedApprovals) {
        // Merge, don't overwrite: see the matching comment in `selectThread`.
        pendingPrompts.value = [...queuedApprovals, ...pendingPrompts.value]
        pendingPromptsByThread.delete(result.threadId)
      }
      // Seed the assistant message placeholder so the UI can show
      // tokens as they stream in.
      const list = messagesByThread.value[result.threadId] ?? []
      if (!list.some((message) => message.id === result.userMessageId))
        list.push(
          messageRow({
            id: result.userMessageId,
            threadId: result.threadId,
            parentId: null,
            role: 'user',
            content,
            modelId: null,
            finishReason: 'complete',
          }),
        )
      if (!list.some((message) => message.id === result.assistantMessageId))
        list.push(
          messageRow({
            id: result.assistantMessageId,
            threadId: result.threadId,
            parentId: result.userMessageId,
            role: 'assistant',
            content: '',
            modelId: sendModelId,
            finishReason: null,
          }),
        )
      messagesByThread.value[result.threadId] = list
      if (showInActiveConversation) {
        streamingMessageId.value = result.assistantMessageId
        streamingThreadId.value = result.threadId
        streamingBuffer.value = ''
        retryingMessageId.value = null
      } else {
        streams.park(result.threadId, result.assistantMessageId)
      }
      streams.endSetup(setup, activeThreadId.value)
      reasoningByMessage.value = {
        ...reasoningByMessage.value,
        [result.assistantMessageId]: '',
      }
      const queuedToolEvents = pendingToolEvents.get(result.threadId)
      if (queuedToolEvents) {
        pendingToolEvents.delete(result.threadId)
        for (const event of queuedToolEvents) {
          if ('toolName' in event) handleToolCall(event, true)
          else handleToolResult(event, true)
        }
      }
      replayPendingStream(result.assistantMessageId)
      const completedTurn = pendingTurnCompletions.get(result.threadId)
      pendingTurnCompletions.delete(result.threadId)
      if (completedTurn) {
        await handleTurnComplete(completedTurn)
      } else {
        // A failed list refresh must not turn an accepted send into a retry.
        await refreshThreads().catch((e: unknown) => {
          const message = errString(e)
          if (showInActiveConversation) lastError.value = message
          else chatTranscript.setThreadError(result.threadId, message)
        })
      }
      // The reader just sent this message: show it, wherever they had scrolled to.
      if (showInActiveConversation) await scrollToBottom({ force: true })
    } catch (e: unknown) {
      if (setup.cancelled) return
      // The initial invoke may have been accepted even when its response was
      // lost. Keep the exact same key available for a safe retry; stream
      // errors are handled separately and deliberately do not retry.
      failedSends.value[failedKey] = request
      const message = errString(e)
      chatTranscript.setThreadError(failedKey, message)
      if (activeThreadId.value === selectedThreadAtStart)
        lastError.value = message
      streams.endSetup(setup, activeThreadId.value)
    }
  }

  /**
   * Applies what arrived for a turn's assistant message before the turn was registered (tokens,
   * reasoning, a retry reset, the end of a step) and forgets it, so that nothing of it is lost and no
   * buffer stays behind.
   */
  function replayPendingStream(messageId: string) {
    const pending = pendingStreamEvents.get(messageId)
    pendingStreamEvents.delete(messageId)
    if (pending?.retryReset) {
      const parked = streams.parkedForMessage(messageId)
      if (parked) {
        parked.buffer = ''
        parked.retryingMessageId = messageId
      } else {
        streamingBuffer.value = ''
        retryingMessageId.value = messageId
      }
      reasoningByMessage.value = {
        ...reasoningByMessage.value,
        [messageId]: '',
      }
    }
    if (pending?.tokens || pending?.reasoning) {
      handleToken({
        messageId: messageId,
        delta: pending?.tokens ?? '',
        reasoning: pending?.reasoning ? pending.reasoning : null,
      })
    }
    if (pending?.error) {
      handleError(pending.error)
    } else if (pending?.complete) {
      handleComplete(pending.complete)
    }
  }

  const { sendingKeys } = useQueuedSend({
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
    send: (entry) => send(false, entry),
  })

  /**
   * Writes a dictated transcript into the composer (FR-004) and, when
   * auto-send is on, sends it immediately through the same path as manually
   * typed input (FR-005) — same gating as pressing Enter, so it silently
   * stays in the field if e.g. no model is loaded yet.
   */
  function onVoiceTranscript(text: string, autoSend: boolean) {
    input.value = appendTranscript(input.value, text)
    if (autoSend) void send()
  }

  /** Requests cancellation of the active generation. */
  async function abort() {
    const setup = streams.setupOf(activeThreadId.value)
    if (setup && !setup.invoked) {
      // The session model is still loading; there is no chat generation to abort yet.
      streams.cancelSetup(setup, activeThreadId.value)
      setup.restore()
      return
    }
    try {
      // Only the open conversation's turn stops; the others go on (spec 068 research R1).
      if (activeThreadId.value) {
        await chat.abortAsync(activeThreadId.value)
      } else if (setup) {
        // A new conversation has no thread id until send_message replies; target its deterministic
        // turn id through the send key so stopping it cannot cancel other parked conversations.
        await chat.abortAsync(null, setup.idempotencyKey)
      }
    } catch (e: unknown) {
      lastError.value = errString(e)
    }
  }

  /** Stops every turn of this tab, the open conversation's and the parked ones (closing the tab).
   * Other tabs' turns go on. */
  async function abortAll() {
    const turns = new Map(
      streams.parkedStreams().map((s) => [s.threadId, s.messageId]),
    )
    if (streamingThreadId.value && streamingMessageId.value)
      turns.set(streamingThreadId.value, streamingMessageId.value)
    const keys = new Set(sendingKeys)
    for (const setup of streams.pendingSetups()) {
      if (setup.invoked) keys.add(setup.idempotencyKey)
      else streams.cancelSetup(setup, activeThreadId.value)
    }
    try {
      await Promise.all([
        ...[...turns].map(([threadId, turnId]) =>
          chat.abortAsync(threadId, null, turnId),
        ),
        ...[...keys].map((key) => chat.abortAsync(null, key)),
      ])
    } catch (e: unknown) {
      lastError.value = errString(e)
    }
  }

  /** Clears the active conversation so the next send creates a new thread. */
  async function newChat() {
    // The turn of the conversation left keeps running, parked (spec 068 research R1); only a send
    // that is still being set up holds the window.
    if (turnSetupPending.value || modelLoadPending.value) return
    if (activeThreadId.value && pendingPrompts.value.length > 0) {
      const queued = pendingPromptsByThread.get(activeThreadId.value) ?? []
      pendingPromptsByThread.set(activeThreadId.value, [
        ...queued,
        ...pendingPrompts.value,
      ])
      pendingPrompts.value = []
    }
    if (!activeThreadId.value) {
      // The new conversation on screen is dropped, and a send that failed in it with it.
      chatTranscript.clearThreadError(NEW_CONVERSATION)
      forgetFailed(NEW_CONVERSATION)
    }
    streams.switchTo(null)
    activeThreadId.value = null
    chatTranscript.activateThreadError(null)
    // A new session starts with the last model picked in the model menu (spec 006).
    void chat.useSessionModelAsync(null).catch(() => {})
    input.value = ''
    attachments.value = []
    streamingMessageId.value = null
    streamingThreadId.value = null
    streamingBuffer.value = ''
    // What parked turns streamed so far belongs to them, not to the conversation just left.
    reasoningByMessage.value = streams.reasoningOfParked(
      reasoningByMessage.value,
    )
    expandedReasoning.value = new Set()
    pendingStreamEvents.clear()
    void resetTextarea()
  }

  /** Expands or collapses one message's reasoning accordion. */
  function setReasoningExpanded(messageId: string, expanded: boolean) {
    const next = new Set(expandedReasoning.value)
    if (expanded) next.add(messageId)
    else next.delete(messageId)
    expandedReasoning.value = next
  }

  return {
    send,
    abort,
    abortAll,
    newChat,
    canRetrySend,
    setReasoningExpanded,
    onVoiceTranscript,
    activeAgentCount,
    lastAgentBatchSize,
    handleAgentActivity,
    resetAgentActivity,
  }
}
