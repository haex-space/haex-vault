/*
 * Chat IPC wrappers: thin `invoke`/`listen` calls over the backend's commands and events. The wire and event
 * types are in `useChatTypes.ts` and re-exported from here; the model-load events are in
 * `useModelLoadEvents.ts`.
 */
import type {
  CompactionEvent,
  DelegateOwnWebEvent,
  DelegateToolsUnavailableEvent,
  ProfileRestrictedEvent,
} from '~/lib/chat/toolNotice'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { utcOffsetMinutes } from '~/lib/assistant/wire'
import type {
  AgentActivityEvent,
  AttachmentInfo,
  AttachmentInput,
  InjectMessageResult,
  LoadedModelInfo,
  Message,
  MessageCompleteEvent,
  MessageErrorEvent,
  MessageInjectedEvent,
  RetryEvent,
  SendMessageArgs,
  SendMessageResult,
  Thread,
  TokenEvent,
  ToolAvailabilityEvent,
  ToolCallEvent,
  ToolPermissionRequestEvent,
  ToolResultEvent,
  TurnCompleteEvent,
} from './useChatTypes'
import { useModelLoadEvents } from './useModelLoadEvents'

export type * from './useChatTypes'

/**
 * Chat runtime: thread + message CRUD, model load/unload, streaming
 * send with three companion Tauri events (`chat-token`,
 * `chat-message-complete`, `chat-message-error`).
 */
export function useChat() {
  let sessionModelQueue: Promise<void> = Promise.resolve()
  const modelLoadEvents = useModelLoadEvents()

  /** Lists chat threads for the active instance. */
  async function listThreadsAsync(): Promise<Thread[]> {
    return await invoke<Thread[]>('list_threads')
  }

  /** Lists persisted messages in chronological order for one thread. */
  async function listMessagesAsync(threadId: string): Promise<Message[]> {
    return await invoke<Message[]>('list_messages', { threadId })
  }

  /** Creates and returns an empty chat thread. */
  async function createThreadAsync(title?: string): Promise<Thread> {
    return await invoke<Thread>('create_thread', {
      args: { title: title ?? null },
    })
  }

  /** Persists a trimmed thread title and returns the refreshed thread. */
  async function renameThreadAsync(
    threadId: string,
    title: string,
  ): Promise<Thread> {
    return await invoke<Thread>('rename_thread', {
      args: { threadId, title },
    })
  }

  /** Deletes one persisted thread and all of its messages. */
  async function deleteThreadAsync(threadId: string): Promise<void> {
    await invoke('delete_thread', { args: { threadId } })
  }

  /** Persists a user turn and starts streaming the assistant response. */
  async function sendMessageAsync(
    args: SendMessageArgs,
  ): Promise<SendMessageResult> {
    const idempotencyKey = args.idempotencyKey ?? crypto.randomUUID()
    const result = await invoke<Omit<SendMessageResult, 'idempotencyKey'>>(
      'send_message',
      {
        // The model is told the user's local date and time.
        args: { ...args, idempotencyKey, utcOffsetMinutes: utcOffsetMinutes() },
      },
    )
    return { ...result, idempotencyKey }
  }

  /** Hands a message to the running turn of `threadId` (spec 072 FR-095). */
  async function injectMessageAsync(args: {
    threadId: string
    text: string
    attachments: AttachmentInput[]
    idempotencyKey: string
  }): Promise<InjectMessageResult> {
    return await invoke<InjectMessageResult>('chat_inject_message', { args })
  }

  /** Takes back a message the running turn has not taken yet; `false` when it took it. */
  async function withdrawInjectionAsync(
    idempotencyKey: string,
  ): Promise<boolean> {
    const result = await invoke<{ withdrawn: boolean }>(
      'chat_withdraw_injection',
      { args: { idempotencyKey } },
    )
    return result.withdrawn
  }

  /**
   * Stops the turn of one conversation (`threadId`), or every running turn without one. The turns
   * of other conversations go on (spec 068 research R1). Stopping a turn that is not running is not
   * an error. `turnId` stops exactly that turn and not one another tab started there meanwhile.
   */
  async function abortAsync(
    threadId?: string | null,
    idempotencyKey?: string | null,
    turnId?: string | null,
  ): Promise<void> {
    if (threadId || idempotencyKey || turnId) {
      await invoke('abort_current_generation', {
        args: { threadId, idempotencyKey, turnId },
      })
      return
    }
    await invoke('abort_current_generation')
  }

  /**
   * Classifies a file the user is about to attach and reports whether the
   * given model/backend can actually use it (contracts/tauri-commands.md
   * `inspect_attachment`). Called right after the file picker resolves a
   * path, before it's added to the composer's attachment list.
   */
  async function inspectAttachmentAsync(
    path: string,
    modelId: string,
  ): Promise<AttachmentInfo> {
    return await invoke<AttachmentInfo>('inspect_attachment', { path, modelId })
  }

  /** Resolves an open `tool-permission-request` (contracts §respond_tool_permission). */
  async function respondToolPermissionAsync(
    requestId: string,
    decision: 'allow' | 'deny',
  ): Promise<void> {
    await invoke('respond_tool_permission', {
      args: { requestId, decision },
    })
  }

  /**
   * Loads a model into the chat session. Accepts a composite api_key id
   * (`"<provider_uuid>:claude-opus-5"`) or the id of the active local model, which is already in
   * memory; the chat never loads a local model itself (`activateLocalModelAsync` does).
   */
  async function loadModelAsync(modelId: string): Promise<LoadedModelInfo> {
    return await invoke<LoadedModelInfo>('load_model', { modelId })
  }

  /**
   * Loads the installed local model into memory and makes it the active one; the one that was
   * active is unloaded. Runs the pre-load integrity check (spec 005 §"load_model und lokale
   * Integritätsprüfung"). Has nothing to do with the model the chat session uses.
   */
  async function activateLocalModelAsync(
    modelId: string,
  ): Promise<LoadedModelInfo> {
    return await invoke<LoadedModelInfo>('activate_local_model', { modelId })
  }

  /**
   * Explicit, confirmation-gated bypass of the pre-load integrity check — the `load_untrusted`
   * action of the integrity dialog. Marks the model `untrusted` and activates the file currently
   * on disk as-is; never touches the expected `fileSha256`.
   */
  async function activateLocalModelWithIntegrityOverrideAsync(
    modelId: string,
  ): Promise<LoadedModelInfo> {
    return await invoke<LoadedModelInfo>(
      'activate_local_model_with_integrity_override',
      { modelId },
    )
  }

  /** Unloads the active local model; a chat session that ran it ends with it. */
  async function deactivateLocalModelAsync(): Promise<void> {
    await invoke('deactivate_local_model')
  }

  /** The active local model, or `null` when none is loaded. */
  async function activeLocalModelInfoAsync(): Promise<LoadedModelInfo | null> {
    return await invoke<LoadedModelInfo | null>('active_local_model_info')
  }

  /**
   * The person picked `modelId` in the model menu: loads it and remembers it as the model a new
   * session starts with (spec 002 FR-009 as amended 2026-11-02). With `threadId`, the session open
   * in the window answers with it from now on too, typed or spoken (operator 2026-11-06).
   */
  async function selectModelAsync(
    modelId: string,
    threadId: string | null = null,
  ): Promise<LoadedModelInfo> {
    return await invoke<LoadedModelInfo>('select_model', { modelId, threadId })
  }

  /**
   * Loads the model of the session `threadId` when another one is loaded: a continued session
   * keeps its model, a new one (`null`) starts with the last picked model (spec 006).
   */
  async function useSessionModelAsync(threadId: string | null): Promise<void> {
    const pending = sessionModelQueue.then(async () => {
      await invoke('use_session_model', { threadId })
    })
    sessionModelQueue = pending.catch(() => {})
    await pending
  }

  /** Returns metadata for the loaded model, or `null` when none is loaded. */
  async function activeModelInfoAsync(): Promise<LoadedModelInfo | null> {
    return await invoke<LoadedModelInfo | null>('active_model_info')
  }

  /** Subscribes to streamed token deltas and returns the unlisten function. */
  async function onToken(
    handler: (e: TokenEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<TokenEvent>('chat-token', (ev) => handler(ev.payload))
  }

  /** Subscribes to successful generation completions and returns the unlisten function. */
  async function onMessageComplete(
    handler: (e: MessageCompleteEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<MessageCompleteEvent>('chat-message-complete', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to failed generations and returns the unlisten function. */
  async function onMessageError(
    handler: (e: MessageErrorEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<MessageErrorEvent>('chat-message-error', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to persisted tool calls and returns the unlisten function. */
  async function onToolCall(
    handler: (e: ToolCallEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ToolCallEvent>('chat-tool-call', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to persisted tool results and returns the unlisten function. */
  async function onToolResult(
    handler: (e: ToolResultEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ToolResultEvent>('chat-tool-result', (ev) =>
      handler(ev.payload),
    )
  }

  /**
   * Subscribes to the turn's terminal event and returns the unlisten
   * function. This — not `chat-message-complete`/`chat-message-error` — is
   * the signal to clear `streamingMessageId`/`busy`, since a turn can span
   * multiple steps (contracts/tauri-commands.md).
   */
  async function onTurnComplete(
    handler: (e: TurnCompleteEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<TurnCompleteEvent>('chat-turn-complete', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-message-injected` and returns the unlisten function (spec 072 FR-096). */
  async function onMessageInjected(
    handler: (e: MessageInjectedEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<MessageInjectedEvent>('chat-message-injected', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-agent-activity` and returns the unlisten function. */
  async function onAgentActivity(
    handler: (e: AgentActivityEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<AgentActivityEvent>('chat-agent-activity', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-retry` and returns the unlisten function. */
  async function onRetry(
    handler: (e: RetryEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<RetryEvent>('chat-retry', (ev) => handler(ev.payload))
  }

  /** Subscribes to `tool-permission-request` and returns the unlisten function. */
  async function onToolPermissionRequest(
    handler: (e: ToolPermissionRequestEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ToolPermissionRequestEvent>(
      'tool-permission-request',
      (ev) => handler(ev.payload),
    )
  }

  /** Subscribes to `chat-tool-availability` and returns the unlisten function. */
  async function onToolAvailability(
    handler: (e: ToolAvailabilityEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ToolAvailabilityEvent>('chat-tool-availability', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-delegate-tools-unavailable` (spec 102 FR-012) and returns the unlisten
   * function. */
  async function onDelegateToolsUnavailable(
    handler: (e: DelegateToolsUnavailableEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<DelegateToolsUnavailableEvent>(
      'chat-delegate-tools-unavailable',
      (ev) => handler(ev.payload),
    )
  }

  /** Subscribes to `chat-delegate-own-web` (spec 102 FR-013) and returns the unlisten function. */
  async function onDelegateOwnWeb(
    handler: (e: DelegateOwnWebEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<DelegateOwnWebEvent>('chat-delegate-own-web', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-compaction` (spec 086) and returns the unlisten function. */
  async function onCompaction(
    handler: (e: CompactionEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<CompactionEvent>('chat-compaction', (ev) =>
      handler(ev.payload),
    )
  }

  /** Subscribes to `chat-profile-restricted` (spec 083 US5) and returns the unlisten function. */
  async function onProfileRestricted(
    handler: (e: ProfileRestrictedEvent) => void,
  ): Promise<UnlistenFn> {
    return await listen<ProfileRestrictedEvent>(
      'chat-profile-restricted',
      (ev) => handler(ev.payload),
    )
  }

  return {
    listThreadsAsync,
    listMessagesAsync,
    createThreadAsync,
    renameThreadAsync,
    deleteThreadAsync,
    sendMessageAsync,
    injectMessageAsync,
    withdrawInjectionAsync,
    abortAsync,
    inspectAttachmentAsync,
    respondToolPermissionAsync,
    loadModelAsync,
    selectModelAsync,
    useSessionModelAsync,
    activateLocalModelAsync,
    activateLocalModelWithIntegrityOverrideAsync,
    deactivateLocalModelAsync,
    activeLocalModelInfoAsync,
    activeModelInfoAsync,
    onToken,
    onMessageComplete,
    onMessageError,
    onToolCall,
    onToolResult,
    onAgentActivity,
    onRetry,
    onTurnComplete,
    onMessageInjected,
    onToolPermissionRequest,
    onToolAvailability,
    onProfileRestricted,
    onCompaction,
    onDelegateOwnWeb,
    onDelegateToolsUnavailable,
    ...modelLoadEvents,
  }
}
