import { computed, reactive, type Ref } from 'vue'
import type {
  AgentActivityEvent,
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
import type { QueueEntry } from '~/lib/chat/messageQueue'
import { messageRow } from '~/lib/chat/messageRow'

/**
 * Composer send/cancel/new-conversation flow — extracted from
 * `src/pages/chat/[instance].vue` (spec 015-workspace-shell, T006, plan
 * research R10). `input`, `busy`, `pendingSend` and `turnSetupPending`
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
  busy: Ref<boolean>,
  pendingSend: Ref<SendMessageArgs | null>,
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
  let sendGeneration = 0
  let sendInvocationStarted = false
  let activeSendIdempotencyKey: string | null = null

  // Live sub-agent activity for the Claude Code delegate (spec
  // 011-composer-toolbar-parity Story 2), keyed by turn so parked turns do
  // not overwrite the activity shown for the open conversation.
  const agentActivity = reactive(
    new Map<string, { activeCount: number; batchSize: number | null }>(),
  )
  const activeAgentCount = computed(
    () => agentActivity.get(streamingMessageId.value ?? '')?.activeCount ?? 0,
  )
  const lastAgentBatchSize = computed(
    () => agentActivity.get(streamingMessageId.value ?? '')?.batchSize ?? null,
  )

  function handleAgentActivity(e: AgentActivityEvent) {
    const previous = agentActivity.get(e.messageId)
    agentActivity.set(e.messageId, {
      activeCount: e.activeCount,
      batchSize: e.batchSize ?? previous?.batchSize ?? null,
    })
  }

  function resetAgentActivity(messageId: string | null) {
    if (messageId) agentActivity.delete(messageId)
  }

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
    const retry = retryPending ? pendingSend.value : null
    const content = retry?.content ?? entry?.text ?? input.value.trim()
    // A queued message is not held back by the state of the field: it was accepted when it was typed,
    // and a send that cannot start fails into the retry path, never silently.
    if (!content || (sendDisabled.value && !entry)) return
    const generation = ++sendGeneration
    sendInvocationStarted = false
    if (!retry && !entry) input.value = ''
    busy.value = true
    lastError.value = null
    const selectedThreadAtStart = activeThreadId.value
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
    activeSendIdempotencyKey = request.idempotencyKey ?? null
    if (request.threadId) chatTranscript.clearThreadError(request.threadId)
    pendingSend.value = null
    if (!retry && !entry) attachments.value = []
    turnSetupPending.value = true
    try {
      // A thread selection starts this load in the background. Await it again here so a fast
      // send cannot reserve the chat operation first and use the previously loaded model.
      await chat.useSessionModelAsync(request.threadId ?? null)
      if (generation !== sendGeneration) return
      const sendModelId = activeModel.value?.modelId ?? null
      sendInvocationStarted = true
      const result = await chat.sendMessageAsync(request)
      activeSendIdempotencyKey = null
      // Messages queued while the first turn of a new conversation was set up belong to it now.
      queue.adoptNew(result.threadId)
      if (retry) {
        // A replay returns the original IDs without emitting another turn.
        // Recover a completed answer when the initial invoke response was lost.
        const persisted = await chat.listMessagesAsync(result.threadId)
        messagesByThread.value[result.threadId] = persisted
        const completed = persisted.find(
          (message) => message.id === result.assistantMessageId,
        )
        if (completed?.finishReason) {
          turnSetupPending.value = false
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
            busy.value = activeThreadId.value
              ? streams.isRunning(activeThreadId.value)
              : false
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
      turnSetupPending.value = false
      if (showInActiveConversation) {
        streamingMessageId.value = result.assistantMessageId
        streamingThreadId.value = result.threadId
        streamingBuffer.value = ''
        retryingMessageId.value = null
      } else {
        streams.park(result.threadId, result.assistantMessageId)
        busy.value = activeThreadId.value
          ? streams.isRunning(activeThreadId.value)
          : false
      }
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
      if (generation !== sendGeneration) return
      // The initial invoke may have been accepted even when its response was
      // lost. Keep the exact same key available for a safe retry; stream
      // errors are handled separately and deliberately do not retry.
      pendingSend.value = request
      const message = errString(e)
      if (request.threadId)
        chatTranscript.setThreadError(request.threadId, message)
      if (activeThreadId.value === selectedThreadAtStart)
        lastError.value = message
      busy.value = activeThreadId.value
        ? streams.isRunning(activeThreadId.value)
        : false
      turnSetupPending.value = false
      if (!sendInvocationStarted) activeSendIdempotencyKey = null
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

  /**
   * Sends a queued message as an ordinary turn of its own conversation once that conversation's turn
   * has ended (spec 072 FR-094, T168). In the open conversation it takes the normal send path. In
   * another one (its turn ended while this one is open) the host resolves that conversation's own
   * model, and the turn runs parked, so the open conversation's streaming refs stay untouched; a
   * turn that already ended when the answer arrives is closed from its persisted row, as a replayed
   * send is.
   */
  async function sendQueued(entry: QueueEntry<ComposerAttachment>) {
    if (entry.threadId === activeThreadId.value) {
      await send(false, entry)
      return
    }
    let result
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
    }
    streams.registerParked(result.threadId, result.assistantMessageId)
    reasoningByMessage.value = {
      ...reasoningByMessage.value,
      [result.assistantMessageId]: '',
    }
    // What the turn sent before the host answered goes to its parked state; the placeholder below is
    // made from that buffer.
    replayPendingStream(result.assistantMessageId)
    try {
      const persisted = await chat.listMessagesAsync(result.threadId)
      const row = persisted.find((m) => m.id === result.assistantMessageId)
      // The host stores the assistant row when the turn ends: a turn still generating has none yet,
      // and the tokens that arrive have nothing to land in without a placeholder, as in `send`.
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
                '',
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
        // The conversation was opened while the host answered: its turn is the open one's now.
        streams.restore(result.threadId)
      }
    } catch (e: unknown) {
      chatTranscript.setThreadError(result.threadId, errString(e))
    }
  }
  queue.setSender(sendQueued)

  /**
   * Writes a dictated transcript into the composer (FR-004) and, when
   * auto-send is on, sends it immediately through the same path as manually
   * typed input (FR-005) — same gating as pressing Enter, so it silently
   * stays in the field if e.g. no model is loaded yet.
   */
  function onVoiceTranscript(text: string, autoSend: boolean) {
    input.value = text
    if (autoSend) void send()
  }

  /** Requests cancellation of the active generation. */
  async function abort() {
    if (turnSetupPending.value && !sendInvocationStarted) {
      // The session model is still loading; there is no chat generation to abort yet. Prevent the
      // pending preflight from starting a send after the page has been left.
      sendGeneration++
      busy.value = false
      turnSetupPending.value = false
      return
    }
    try {
      // Only the open conversation's turn stops; the others go on (spec 068 research R1).
      if (activeThreadId.value) {
        await chat.abortAsync(activeThreadId.value)
      } else if (sendInvocationStarted && activeSendIdempotencyKey) {
        // A new conversation has no thread id until send_message replies; target its deterministic
        // turn id through the send key so stopping it cannot cancel other parked conversations.
        await chat.abortAsync(null, activeSendIdempotencyKey)
      }
    } catch (e: unknown) {
      lastError.value = errString(e)
    }
  }

  /** Stops every running turn, the open conversation's and the parked ones (closing the tab). */
  async function abortAll() {
    if (turnSetupPending.value && !sendInvocationStarted) {
      sendGeneration++
      busy.value = false
      turnSetupPending.value = false
    }
    try {
      await chat.abortAsync()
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
    setReasoningExpanded,
    onVoiceTranscript,
    activeAgentCount,
    lastAgentBatchSize,
    handleAgentActivity,
    resetAgentActivity,
  }
}
