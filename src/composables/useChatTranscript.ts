// Maintainability exception (spaex 500-LoC rule): the handlers of one event stream. A token, tool
// call or turn end can arrive before its target is ready, and every handler parks in or drains the
// same pending maps and streaming refs; split apart, each piece would need them all passed in.
// Split plan: the tool events (`handleToolCall`, `handleToolResult`, `pendingToolEvents`) into
// `useChatToolEvents`, and the per-thread error state (`errorsByThread`, `activateThreadError`,
// `setThreadError`, `clearThreadError`) into `useThreadErrors`; tokens, retry, completion and the
// turn end stay here.
import type { Ref } from 'vue'
import { NEW_CONVERSATION } from '~/lib/chat/messageQueue'
import type {
  Message,
  MessageCompleteEvent,
  MessageErrorEvent,
  RetryEvent,
  TokenEvent,
  ToolCallEvent,
  ToolPermissionRequestEvent,
  ToolResultEvent,
  TurnCompleteEvent,
  useChat,
} from '~/composables/useChat'
import type { ChoiceRequestEvent, PendingPrompt } from '~/lib/chat/prompts'
import type { ParkedStream, useChatStreams } from '~/composables/useChatStreams'

type PendingStreamEvents = {
  tokens: string
  reasoning: string
  retryReset?: boolean
  complete?: MessageCompleteEvent
  error?: MessageErrorEvent
}

/**
 * Transcript state and the streaming/tool-call/turn-completion event
 * handlers that keep it consistent — extracted from
 * `src/pages/chat/[instance].vue` (2026-09-15 review, split step 2/4). See
 * that file's own history for the rest of the page's split plan.
 *
 * The three "pending" maps buffer events that arrive before their target
 * is ready to receive them: a token/complete/error for a message not yet
 * the active stream (`pendingStreamEvents`), a tool call/result for a
 * thread not yet active or still mid-`send()` (`pendingToolEvents`), and
 * a turn-complete that lands while `send()` is still seeding placeholders
 * (`pendingTurnCompletions`, drained by `send()` itself). `turnTerminalWaiters`
 * is unrelated to those three but travels with them since
 * `waitForTurnTerminal`/`resolveTurnTerminal` are its only accessors —
 * `hasPendingTurn`/`waitForTurnTerminal` are called by the thread sidebar's
 * `confirmDelete` (a cross-composable call, not a layering mistake).
 */
export function useChatTranscript(
  chat: ReturnType<typeof useChat>,
  messagesByThread: Ref<Record<string, Message[]>>,
  activeThreadId: Ref<string | null>,
  streamingMessageId: Ref<string | null>,
  streamingThreadId: Ref<string | null>,
  streamingBuffer: Ref<string>,
  reasoningByMessage: Ref<Record<string, string>>,
  retryingMessageId: Ref<string | null>,
  busy: Ref<boolean>,
  turnSetupPending: Ref<boolean>,
  lastError: Ref<string | null>,
  pendingPrompts: Ref<PendingPrompt[]>,
  pendingPromptsByThread: Map<string, PendingPrompt[]>,
  refreshThreads: () => Promise<void>,
  scrollToBottom: (options?: { force?: boolean }) => Promise<void>,
  errString: (e: unknown) => string,
  streams: ReturnType<typeof useChatStreams>,
  /** A conversation's turn ended, whichever way (spec 072 US9: its message queue goes on). */
  onTurnEnded: (e: TurnCompleteEvent) => void = () => {},
) {
  const pendingStreamEvents = new Map<string, PendingStreamEvents>()
  const pendingToolEvents = new Map<
    string,
    Array<ToolCallEvent | ToolResultEvent>
  >()
  const pendingTurnCompletions = new Map<string, TurnCompleteEvent>()
  const turnTerminalWaiters = new Map<string, Set<() => void>>()
  /** The turns whose end is being applied right now (by assistant message id). A second report of the
   * same end, such as the live event and the persisted row of a queued turn (spec 072 T168), must not
   * apply it again while the first still reloads: that would clear the open conversation's streaming
   * state a second time and let the message queue send twice. */
  const endingTurns = new Set<string>()
  const errorsByThread = new Map<string, string>()

  function hasPendingTurn(threadId: string): boolean {
    return (
      streamingThreadId.value === threadId ||
      streams.isParked(threadId) ||
      streams.isSettingUp(threadId) ||
      pendingPromptsByThread.has(threadId) ||
      (activeThreadId.value === threadId && pendingPrompts.value.length > 0)
    )
  }

  function waitForTurnTerminal(threadId: string): Promise<boolean> {
    if (!hasPendingTurn(threadId)) return Promise.resolve(true)
    return new Promise((resolve) => {
      const waiters = turnTerminalWaiters.get(threadId) ?? new Set<() => void>()
      const timeout = setTimeout(() => {
        waiters.delete(finish)
        if (waiters.size === 0) turnTerminalWaiters.delete(threadId)
        resolve(false)
      }, 10_000)
      const finish = () => {
        clearTimeout(timeout)
        waiters.delete(finish)
        if (waiters.size === 0) turnTerminalWaiters.delete(threadId)
        resolve(true)
      }
      waiters.add(finish)
      turnTerminalWaiters.set(threadId, waiters)
    })
  }

  function resolveTurnTerminal(threadId: string) {
    const waiters = turnTerminalWaiters.get(threadId)
    if (!waiters) return
    for (const waiter of [...waiters]) waiter()
  }

  function pendingFor(messageId: string): PendingStreamEvents {
    const existing = pendingStreamEvents.get(messageId)
    if (existing) return existing
    const pending: PendingStreamEvents = { tokens: '', reasoning: '' }
    pendingStreamEvents.set(messageId, pending)
    return pending
  }

  /** Adds a token to the message it belongs to. `parked` is the turn of a conversation that is not
   * open: its buffer and retry marker are kept with it, and nothing scrolls. */
  function applyToken(e: TokenEvent, threadId: string, parked?: ParkedStream) {
    if (parked) {
      if (parked.retryingMessageId === e.messageId)
        parked.retryingMessageId = null
      if (e.delta) parked.buffer += e.delta
    } else {
      if (retryingMessageId.value === e.messageId)
        retryingMessageId.value = null
      if (e.delta) streamingBuffer.value += e.delta
    }
    if (e.delta) {
      const list = messagesByThread.value[threadId] ?? []
      const idx = list.findIndex((m) => m.id === e.messageId)
      const existing = list[idx]
      if (idx !== -1 && existing) {
        list[idx] = { ...existing, content: existing.content + e.delta }
        messagesByThread.value[threadId] = list
      }
    }
    if (e.reasoning) {
      const prev = reasoningByMessage.value[e.messageId] ?? ''
      reasoningByMessage.value = {
        ...reasoningByMessage.value,
        [e.messageId]: prev + e.reasoning,
      }
    }
    if (!parked) scrollToBottom()
  }

  function handleToken(e: TokenEvent) {
    const threadId = streamingThreadId.value
    if (streamingMessageId.value !== e.messageId || !threadId) {
      const parked = streams.parkedForMessage(e.messageId)
      if (parked) {
        applyToken(e, parked.threadId, parked)
        return
      }
      const pending = pendingFor(e.messageId)
      if (e.delta) pending.tokens += e.delta
      if (e.reasoning) pending.reasoning += e.reasoning
      return
    }
    applyToken(e, threadId)
  }

  /** `chat-retry`: the attempt whose partial text was already shown just
   * got discarded — clear it and show "retrying…" instead (T039). Preserve
   * the reset when the event lands before `send()` installs its placeholder. */
  function handleRetry(e: RetryEvent) {
    const threadId = streamingThreadId.value
    const parked =
      streamingMessageId.value === e.assistantMessageId && threadId
        ? undefined
        : streams.parkedForMessage(e.assistantMessageId)
    if (
      !parked &&
      (streamingMessageId.value !== e.assistantMessageId || !threadId)
    ) {
      const pending = pendingFor(e.assistantMessageId)
      pending.tokens = ''
      pending.reasoning = ''
      pending.retryReset = true
      return
    }
    const target = parked ? parked.threadId : (threadId as string)
    if (parked) {
      parked.buffer = ''
      parked.retryingMessageId = e.assistantMessageId
    } else {
      streamingBuffer.value = ''
      retryingMessageId.value = e.assistantMessageId
    }
    reasoningByMessage.value = {
      ...reasoningByMessage.value,
      [e.assistantMessageId]: '',
    }
    const list = messagesByThread.value[target] ?? []
    const idx = list.findIndex((m) => m.id === e.assistantMessageId)
    const existing = list[idx]
    if (idx !== -1 && existing) {
      list[idx] = { ...existing, content: '' }
      messagesByThread.value[target] = list
    }
  }

  // `chat-message-complete` fires per step (a turn can have several); it no
  // longer clears `streamingMessageId`/`busy` or sets a terminal
  // `finishReason` itself — `chat-turn-complete` is the sole source for
  // both, since only it knows whether the turn actually ended in
  // `complete` vs. `tool_limit_reached` (contracts/tauri-commands.md).
  function applyComplete(e: MessageCompleteEvent) {
    const list = messagesByThread.value[e.threadId] ?? []
    const idx = list.findIndex((m) => m.id === e.messageId)
    const existing = list[idx]
    if (idx !== -1 && existing) {
      list[idx] = {
        ...existing,
        promptTokens: e.promptTokens,
        completionTokens: e.completionTokens,
      }
      messagesByThread.value[e.threadId] = list
    }
  }

  function handleComplete(e: MessageCompleteEvent) {
    if (streamingMessageId.value !== e.messageId) {
      if (streams.parkedForMessage(e.messageId)) {
        applyComplete(e)
        return
      }
      const pending = pendingFor(e.messageId)
      pending.complete = e
      delete pending.error
      return
    }
    applyComplete(e)
  }

  function applyError(e: MessageErrorEvent) {
    // Worded: a failure with its own kind (spec 043) or a delegate's code (spec 128). Other
    // failures show their reason.
    const { kind = /delegate\.\w+: /.test(e.reason) ? 'InvalidInput' : '' } = e
    const message = kind ? errString({ kind, reason: e.reason }) : e.reason
    setThreadError(e.threadId, message)
    const list = messagesByThread.value[e.threadId] ?? []
    const idx = list.findIndex((m) => m.id === e.messageId)
    const existing = list[idx]
    if (idx !== -1 && existing) {
      list[idx] = { ...existing, finishReason: 'error' }
      messagesByThread.value[e.threadId] = list
    }
  }

  /** Shows the saved message error for the selected conversation (`null`: a new one), if any. */
  function activateThreadError(threadId: string | null) {
    lastError.value = errorsByThread.get(threadId ?? NEW_CONVERSATION) ?? null
  }

  /** Associates a send/setup error with its conversation without disturbing the open one. */
  function setThreadError(threadId: string, message: string) {
    errorsByThread.set(threadId, message)
    if (activeThreadId.value === threadId) lastError.value = message
  }

  /** Clears a conversation's saved error when it is retried or deleted. */
  function clearThreadError(threadId: string) {
    errorsByThread.delete(threadId)
    if (activeThreadId.value === threadId) lastError.value = null
  }

  function handleError(e: MessageErrorEvent) {
    if (streamingMessageId.value !== e.messageId) {
      if (streams.parkedForMessage(e.messageId)) {
        applyError(e)
        return
      }
      const pending = pendingFor(e.messageId)
      pending.error = e
      delete pending.complete
      return
    }
    applyError(e)
  }

  /** Keeps the streaming placeholder below the tool rows of its own turn.
   *
   * All rounds of a turn stream through one placeholder that `send()` inserted when the turn
   * began, whereas tool rows are appended after it — so without this, the text of every later
   * round would render above the tool calls it follows, until `applyTurnComplete` reloads the
   * persisted order. What the model said before the tool use stays where it was said, as a row
   * of its own (the persisted interim answer); the placeholder moves to the end, empty, to
   * receive the next round. */
  function keepStreamingRowLast(threadId: string) {
    if (streamingThreadId.value !== threadId || !streamingMessageId.value)
      return
    const list = messagesByThread.value[threadId] ?? []
    const idx = list.findIndex((m) => m.id === streamingMessageId.value)
    const placeholder = list[idx]
    if (!placeholder || idx === list.length - 1) return
    const next = [...list]
    next.splice(idx, 1)
    // The reasoning is shown by message id: the round's goes with its text, the next round starts
    // without it.
    const reasoning = reasoningByMessage.value[placeholder.id] ?? ''
    if (placeholder.content.trim() || reasoning.trim()) {
      const id = `${placeholder.id}:before-tools:${list.length}`
      next.splice(idx, 0, {
        ...placeholder,
        id,
        promptTokens: null,
        completionTokens: null,
        finishReason: null,
      })
      if (reasoning)
        reasoningByMessage.value = {
          ...reasoningByMessage.value,
          [id]: reasoning,
          [placeholder.id]: '',
        }
    }
    next.push({ ...placeholder, content: '' })
    messagesByThread.value[threadId] = next
  }

  /** Appends a `tool_call`/`tool_result` row. Only applied once the event's
   * own thread is the one currently open AND that thread's turn placeholder
   * rows are in place — unlike token/complete/error events, these carry no
   * pre-known placeholder to buffer against, so while `send()` is still
   * setting one up (`streams.isSettingUp`) an event for the now-active thread
   * would otherwise render above the user message that triggered it. The
   * row is safely in `chat_messages` regardless; switching back to that
   * thread reloads it via `selectThread`. */
  function handleToolCall(e: ToolCallEvent, restoring = false) {
    if (
      !restoring &&
      (e.threadId !== activeThreadId.value || streams.isSettingUp(e.threadId))
    ) {
      const queued = pendingToolEvents.get(e.threadId) ?? []
      pendingToolEvents.set(e.threadId, [...queued, e])
      return
    }
    const list = messagesByThread.value[e.threadId] ?? []
    if (list.some((message) => message.id === e.messageId)) return
    list.push({
      id: e.messageId,
      threadId: e.threadId,
      parentId: null,
      role: 'tool_call',
      content: '',
      modelId: null,
      promptTokens: null,
      completionTokens: null,
      finishReason: null,
      createdAt: Date.now(),
      toolName: e.toolName,
      toolCallId: null,
      toolInput: JSON.stringify(e.toolInput),
      toolIsError: null,
      toolSource: e.toolSource,
      toolOrigin: e.toolOrigin,
      autonomyMode: null,
    })
    messagesByThread.value[e.threadId] = list
    keepStreamingRowLast(e.threadId)
    if (activeThreadId.value === e.threadId) scrollToBottom()
  }

  function handleToolResult(e: ToolResultEvent, restoring = false) {
    if (
      !restoring &&
      (e.threadId !== activeThreadId.value || streams.isSettingUp(e.threadId))
    ) {
      const queued = pendingToolEvents.get(e.threadId) ?? []
      pendingToolEvents.set(e.threadId, [...queued, e])
      return
    }
    const list = messagesByThread.value[e.threadId] ?? []
    if (list.some((message) => message.id === e.messageId)) return
    list.push({
      id: e.messageId,
      threadId: e.threadId,
      parentId: null,
      role: 'tool_result',
      content: e.content,
      modelId: null,
      promptTokens: null,
      completionTokens: null,
      finishReason: null,
      createdAt: Date.now(),
      toolName: null,
      toolCallId: e.toolCallId,
      toolInput: null,
      toolIsError: e.isError,
      toolSource: null,
      autonomyMode: null,
    })
    messagesByThread.value[e.threadId] = list
    keepStreamingRowLast(e.threadId)
    if (activeThreadId.value === e.threadId) scrollToBottom()
  }

  // The sole place `streamingMessageId`/`busy` get cleared — a turn can
  // span several steps, so only its one terminal event may signal "done"
  // (contracts/tauri-commands.md).
  async function applyTurnComplete(e: TurnCompleteEvent) {
    pendingPromptsByThread.delete(e.threadId)
    if (activeThreadId.value === e.threadId) pendingPrompts.value = []
    const list = messagesByThread.value[e.threadId] ?? []
    const idx = list.findIndex((m) => m.id === e.assistantMessageId)
    const existing = list[idx]
    if (idx !== -1 && existing) {
      list[idx] = { ...existing, finishReason: e.finishReason }
      messagesByThread.value[e.threadId] = list
    }
    try {
      // All rounds stream through one placeholder, whereas persistence has
      // separate interim answers, tool rows, and the terminal answer.
      messagesByThread.value[e.threadId] = await chat.listMessagesAsync(
        e.threadId,
      )
      pendingToolEvents.delete(e.threadId)
      await refreshThreads()
      if (activeThreadId.value === e.threadId) await scrollToBottom()
    } catch (error: unknown) {
      const message = errString(error)
      errorsByThread.set(e.threadId, message)
      if (activeThreadId.value === e.threadId) lastError.value = message
    } finally {
      if (streams.isParked(e.threadId)) {
        // A turn of a conversation that is not open ended: only its own parked state goes.
        streams.forget(e.threadId)
      } else {
        streamingMessageId.value = null
        streamingThreadId.value = null
        streamingBuffer.value = ''
        retryingMessageId.value = null
        busy.value = false
      }
    }
    // After `busy` is cleared: the first queued message of the conversation is sent as a new turn.
    onTurnEnded(e)
  }

  /** Queues a prompt of `threadId`: shown at once for the active thread (each request once),
   * parked for another thread until it is opened. */
  function queuePrompt(threadId: string, prompt: PendingPrompt) {
    if (threadId !== activeThreadId.value) {
      const queued = pendingPromptsByThread.get(threadId) ?? []
      pendingPromptsByThread.set(threadId, [...queued, prompt])
      return
    }
    if (
      !pendingPrompts.value.some((item) => item.requestId === prompt.requestId)
    ) {
      pendingPrompts.value = [...pendingPrompts.value, prompt]
    }
  }

  function handleToolPermissionRequest(e: ToolPermissionRequestEvent) {
    queuePrompt(e.threadId, {
      kind: 'approval',
      requestId: e.requestId,
      toolName: e.toolName,
      toolInput: e.toolInput,
      riskClass: e.riskClass,
      toolSource: e.toolSource,
      toolOrigin: e.toolOrigin,
      memoryPage: e.memoryPage,
      modelName: e.modelName,
    })
  }

  /** A question of the agent (spec 046): queued like an approval, in the same order. */
  function handleChoiceRequest(e: ChoiceRequestEvent) {
    const { threadId, ...request } = e
    queuePrompt(threadId, { kind: 'choice', ...request })
  }

  /** Applies a turn's end once: a report of an end that is being applied returns at once. */
  async function endTurnOnce(e: TurnCompleteEvent) {
    const id = e.assistantMessageId ?? e.threadId
    if (endingTurns.has(id)) return
    endingTurns.add(id)
    try {
      await applyTurnComplete(e)
    } finally {
      endingTurns.delete(id)
    }
    resolveTurnTerminal(e.threadId)
  }

  async function handleTurnComplete(e: TurnCompleteEvent) {
    const parked = streams.parkedForMessage(e.assistantMessageId ?? '')
    if (parked && parked.threadId === e.threadId) {
      // The turn of a conversation that is not open: it ends without touching the open one.
      await endTurnOnce(e)
      return
    }
    if (e.threadId !== streamingThreadId.value) {
      // It may be the turn a send is still setting up: `send()` drains it.
      if (turnSetupPending.value) pendingTurnCompletions.set(e.threadId, e)
      return
    }
    if (
      e.assistantMessageId &&
      streamingMessageId.value !== e.assistantMessageId
    )
      return
    await endTurnOnce(e)
  }

  return {
    pendingStreamEvents,
    pendingToolEvents,
    pendingTurnCompletions,
    turnTerminalWaiters,
    pendingFor,
    applyToken,
    handleToken,
    handleRetry,
    applyComplete,
    handleComplete,
    applyError,
    handleError,
    activateThreadError,
    setThreadError,
    clearThreadError,
    handleToolCall,
    handleToolResult,
    applyTurnComplete,
    handleToolPermissionRequest,
    handleChoiceRequest,
    handleTurnComplete,
    resolveTurnTerminal,
    waitForTurnTerminal,
    hasPendingTurn,
  }
}
