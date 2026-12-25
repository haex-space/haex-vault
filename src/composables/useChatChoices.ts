import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import type { ToolPermissionRequestEvent, useChat } from '~/composables/useChat'
import { dropPrompt, type PromptQueues } from '~/lib/chat/promptQueue'
import type { ChoiceAnswer, ChoiceRequestEvent } from '~/lib/chat/prompts'
import type { WmTabApi } from '~/composables/useWmTab'

/** Listens for the agent's questions (`chat-choice-request`, spec 046). */
export function onChoiceRequest(
  handler: (e: ChoiceRequestEvent) => void,
): Promise<UnlistenFn> {
  return listen<ChoiceRequestEvent>('chat-choice-request', (ev) =>
    handler(ev.payload),
  )
}

/** Listens for approvals that were decided and questions that were answered, in any window or by
 * voice (spec 066 T079, US4). */
function onPromptResolved(
  handler: (requestId: string) => void,
): Promise<UnlistenFn>[] {
  return ['tool-permission-resolved', 'chat-choice-resolved'].map((event) =>
    listen<{ requestId: string }>(event, (ev) => handler(ev.payload.requestId)),
  )
}

/** Answers one open question of the running turn. */
export async function respondChoiceAsync(
  requestId: string,
  answer: ChoiceAnswer,
): Promise<void> {
  await invoke('respond_choice', { args: { requestId, answer } })
}

/** The subscriptions around a turn that waits on the user. Approvals and questions mark the tab as
 * waiting before they queue the prompt; one answered elsewhere takes its prompt away, and the
 * mark with the last one. */
export function promptSubscriptions(
  chat: Pick<ReturnType<typeof useChat>, 'onToolPermissionRequest'>,
  wmTab: Pick<WmTabApi, 'requestAttention' | 'clearAttention'>,
  handlers: {
    handleToolPermissionRequest: (e: ToolPermissionRequestEvent) => void
    handleChoiceRequest: (e: ChoiceRequestEvent) => void
  },
  ...queues: PromptQueues
): Promise<UnlistenFn>[] {
  return [
    chat.onToolPermissionRequest((e) => {
      wmTab.requestAttention()
      handlers.handleToolPermissionRequest(e)
    }),
    onChoiceRequest((e) => {
      wmTab.requestAttention()
      handlers.handleChoiceRequest(e)
    }),
    ...onPromptResolved((requestId) => {
      if (dropPrompt(requestId, ...queues)) wmTab.clearAttention()
    }),
  ]
}
