/*
 * The wire and event types of the chat: what the backend's commands and events exchange, one to one.
 * Split from `useChat.ts`, which re-exports them, so every import of a chat type keeps working.
 */
import type { PendingApproval, RiskClass } from '~/lib/chat/prompts'
import type { ToolAvailability } from '~/lib/chat/toolNotice'
import type { ToolOrigin } from '~/lib/chat/toolOrigin'
import type { AgentKind } from '~/types/bindings/AgentKind'

export interface Thread {
  id: string
  title: string
  lastModelId: string | null
  createdAt: number
  updatedAt: number
  /** `'voice'` for a spoken conversation (spec 066 T051), `null` for a typed one. */
  origin: 'voice' | null
}

export interface Message {
  id: string
  threadId: string
  parentId: string | null
  role:
    'user' | 'assistant' | 'system' | 'tool_call' | 'tool_result' | 'summary'
  content: string
  modelId: string | null
  promptTokens: number | null
  completionTokens: number | null
  finishReason: 'complete' | 'cancelled' | 'error' | 'tool_limit_reached' | null
  createdAt: number
  /** Set only when `role === 'tool_call'` (data-model.md). */
  toolName: string | null
  /** Correlates a `tool_call` row with its `tool_result` row. */
  toolCallId: string | null
  /** JSON text of the tool input. Set only when `role === 'tool_call'`. */
  toolInput: string | null
  /** Set only when `role === 'tool_result'`. */
  toolIsError: boolean | null
  /** `mcp`, `cli`, `action` or `haextension`. Set only when `role === 'tool_call'`. */
  toolSource: string | null
  /** An extension's tool call (spec 018); absent otherwise. */
  toolOrigin?: ToolOrigin
  /** Which autonomy mode the turn ran under (spec
   * 009-autonomous-delegate-mode). `null` for legacy and non-delegate
   * rows — never inferred as `'standard'`. */
  autonomyMode: 'standard' | 'ungated' | 'gated_permissive' | null
}

export interface LoadedModelInfo {
  modelId: string
  name: string
  tokenizerRepo: string
  contextWindow: number | null
  /** The local engine running the model (`llama.cpp`, spec 070); null for a remote one. */
  engine: string | null
  /** Whether a message sent while a turn runs can be put into that turn (spec 072 FR-102); false
   * for a delegate. Absent counts as true: the host decides again when the message is handed over. */
  injectable?: boolean
}

export interface SendMessageArgs {
  threadId?: string | null
  content: string
  systemPrompt?: string
  maxNewTokens?: number
  /**
   * Stable across every retry of the same send. Defaults to a fresh
   * `crypto.randomUUID()` when omitted — pass the same value back in
   * on a frontend retry (e.g. after a network error) so the backend
   * recognizes it and returns the original result instead of creating
   * a second user message (contract §send_message).
   */
  idempotencyKey?: string
  /**
   * The selected reasoning option as a provider-native id (spec 012).
   * `null`/omitted means Auto — the model's own default applies. The backend
   * validates it against the model's cached options and drops one that is no
   * longer offered. Never persisted with the message.
   */
  reasoningOption?: string | null
  /** Files attached to this message (spec 011-composer-toolbar-parity),
   * identified by the path the file picker returned. Scoped to this one
   * send (FR-017) — never carried over to a later message. */
  attachments?: AttachmentInput[]
}

export interface SendMessageResult {
  threadId: string
  userMessageId: string
  assistantMessageId: string
  /** The key used for this send; reuse it when retrying the same invoke. */
  idempotencyKey: string
  /** Names of attachments that could not be read at send time and were
   * excluded (FR-018) — the rest of the message still sent. */
  excludedAttachments: string[]
}

export interface AttachmentInput {
  /** The choice of the open dialog (spec 043: a path or an address). */
  path: string
}

export type AttachmentKind = 'image' | 'document' | 'text'

/** Result of `inspect_attachment` (spec 011-composer-toolbar-parity,
 * contracts/tauri-commands.md) — called right after the file picker
 * resolves a path, before the file is staged in the composer. */
export interface AttachmentInfo {
  name: string
  sizeBytes: number
  /** `null` when the file's extension isn't a supported attachment type
   * at all (`usable` is then always `false`). */
  kind: AttachmentKind | null
  usable: boolean
  reason?: string
}

export interface TokenEvent {
  messageId: string
  delta: string
  /**
   * Reasoning-content delta (chain-of-thought for Harmony-format local
   * models or Anthropic `thinking_delta` events). `null` for chunks
   * that carry only regular content.
   */
  reasoning: string | null
}

export interface MessageCompleteEvent {
  messageId: string
  threadId: string
  promptTokens: number | null
  completionTokens: number | null
  ttftMs: number | null
}

export interface MessageErrorEvent {
  messageId: string
  threadId: string
  reason: string
  /** Set for a failure the chat names itself (spec 043 FR-024). */
  kind?: 'UntrustedCertificate'
}

export interface ToolCallEvent {
  messageId: string
  threadId: string
  toolName: string
  toolInput: unknown
  toolSource: 'mcp' | 'cli' | 'action' | 'haextension'
  toolOrigin?: ToolOrigin
}

export interface ToolResultEvent {
  messageId: string
  threadId: string
  toolCallId: string
  content: string
  isError: boolean
}

/** Fires while a Claude Code delegate response has sub-agents running
 * (spec 011-composer-toolbar-parity) — never emitted by any other backend.
 * `batchSize` is present only on the update where a new batch of that many
 * sub-agents was just confirmed dispatched. */
export interface AgentActivityEvent {
  messageId: string
  activeCount: number
  batchSize?: number
}

/** Fires when the Manual/Auto/Plan gate needs a human decision (contracts/
 * tauri-commands.md). Answered via `respondToolPermissionAsync`. */
export interface ToolPermissionRequestEvent extends Pick<
  PendingApproval,
  'memoryPage' | 'modelName'
> {
  requestId: string
  threadId: string
  toolName: string
  toolInput: unknown
  riskClass: RiskClass
  toolSource: 'mcp' | 'cli' | 'action' | 'haextension'
  toolOrigin?: ToolOrigin
}

/** Fires once per `send_message` call: whether the model got tools (spec 032 US4). */
export interface ToolAvailabilityEvent {
  threadId: string
  state: ToolAvailability
  /** Which delegate runs, for a `delegate` turn (spec 021 US6). */
  delegateKind?: AgentKind
}

/** Fires exactly once per `send_message` call, after that turn's last
 * per-step event — the sole signal to clear `streamingMessageId`/`busy`,
 * since a turn can span multiple steps (contracts/tauri-commands.md). */
export interface TurnCompleteEvent {
  threadId: string
  assistantMessageId: string | null
  finishReason: 'complete' | 'cancelled' | 'error' | 'tool_limit_reached'
}

/** Fires when a message the person sent into the running turn was stored (spec 072 FR-096), after the
 * row is written and before `chat-turn-complete`. */
export interface MessageInjectedEvent {
  threadId: string
  userMessageId: string
  /** The key the window queued the message with. */
  idempotencyKey: string
  /** Attachments that were left out (unreadable, or a kind the model does not take). */
  excludedAttachments: string[]
}

/** What `chat_inject_message` answers (spec 072 FR-095). */
export interface InjectMessageResult {
  /** `takenIn`: the turn stores the message before its next model call, or gives it back by ending.
   * `noRunningTurn`: no turn of that conversation takes it; the message stays a queue entry. */
  outcome: 'takenIn' | 'noRunningTurn'
}

/** Fires on each automatic retry attempt (spec.md FR-012/FR-013) — transient,
 * never persisted to `chat_messages`. The frontend should clear whatever
 * partial text it had already shown for `assistantMessageId` and show a
 * "retrying…" indicator instead, since that text belongs to the discarded,
 * now-being-retried attempt. */
export interface RetryEvent {
  threadId: string
  assistantMessageId: string
  /** 1-based. */
  attempt: number
}

export type ModelLoadPhase =
  'connecting' | 'loading' | 'cuda-jit-warmup' | 'checking' | 'ready'

export interface ModelLoadStatusIdle {
  status: 'idle'
  vaultGeneration: number
}

export interface ModelLoadStatusLoading {
  status: 'loading'
  vaultGeneration: number
  loadId: number
  modelId: string
  modelName: string
  phase: Exclude<ModelLoadPhase, 'ready'>
  providerName?: string
}

export interface ModelLoadStatusReady {
  status: 'ready'
  vaultGeneration: number
  loadId: number
  modelId: string
  modelName: string
}

export interface ModelLoadStatusError {
  status: 'error'
  vaultGeneration: number
  loadId: number
  modelId?: string
  modelName?: string
  code: string
}

export type ModelLoadStatusPayload =
  | ModelLoadStatusIdle
  | ModelLoadStatusLoading
  | ModelLoadStatusReady
  | ModelLoadStatusError

export interface ModelLoadProgressEvent {
  modelId: string
  modelName: string
  phase: ModelLoadPhase
  vaultGeneration: number
  loadId: number
  /** Present only when `phase === 'connecting'` (spec 002 §FR-015b). */
  providerName?: string
}

export interface ModelLoadErrorEvent {
  vaultGeneration: number
  loadId: number
  modelId?: string
  modelName?: string
  code: string
}
