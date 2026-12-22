// What the chat puts into its window's header (spec 072 FR-002a, spec 090-app-header-bar): the
// sidebar button and, at the end, the buttons of the conversation that is open, and the commands
// the events stand for. Pure — relative `.ts` imports, so the Node check script
// (`scripts/check-chat-header.ts`) loads it; texts come in through `t`, so nothing here needs i18n.
import type { WmHeaderControl } from '../../types/bindings/WmHeaderControl.ts'
import type { WmHeaderDescription } from '../../types/bindings/WmHeaderDescription.ts'
import type { WmHeaderEvent } from '../../types/bindings/WmHeaderEvent.ts'
import { sidebarToggle } from '../wm/headerParts.ts'

export type ChatHeaderState = {
  sidebarVisible: boolean
  /** The agent's conversation is open, not one with a contact or the notes. */
  agentOpen: boolean
  /** The agent is answering: a new session waits until it is done. */
  busy: boolean
  /** The open session is a spoken one, so it has a transcript to show. */
  voiceSession: boolean
  transcriptOpen: boolean
  historyOpen: boolean
}

export type Translate = (key: string) => string

/** What a header event asks the chat to do. */
export type ChatHeaderCommand =
  | { kind: 'sidebar' }
  | { kind: 'newContact' }
  | { kind: 'newSession' }
  | { kind: 'history' }
  | { kind: 'transcript' }

export function chatHeader(
  state: ChatHeaderState,
  t: Translate,
): WmHeaderDescription {
  const start = [
    sidebarToggle({
      visible: state.sidebarVisible,
      hideLabel: t('chat.sidebar.hide'),
      showLabel: t('chat.sidebar.show'),
      testId: 'chat-sidebar-toggle',
    }),
  ]
  // A contact or the notes have one conversation each: the pencil starts a conversation with
  // another contact. The agent has sessions: there it starts a new session (spec 072 FR-002a).
  if (!state.agentOpen) {
    return {
      start,
      end: [
        {
          type: 'button',
          id: 'new-conversation',
          label: t('chat.list.newConversation'),
          icon: 'lucide:square-pen',
          testId: 'chat-new-conversation',
        },
      ],
    }
  }
  const end: WmHeaderControl[] = []
  if (state.voiceSession)
    end.push({
      type: 'toggle',
      id: 'transcript',
      label: t('assistant.transcript.title'),
      icon: 'lucide:scroll-text',
      pressed: state.transcriptOpen,
      testId: 'chat-agent-transcript',
    })
  end.push(
    {
      type: 'toggle',
      id: 'history',
      label: t('chat.agent.history'),
      icon: 'lucide:history',
      pressed: state.historyOpen,
      testId: 'chat-history',
    },
    {
      type: 'button',
      id: 'new-session',
      label: t('chat.agent.newSession'),
      icon: 'lucide:square-pen',
      disabled: state.busy,
      testId: 'chat-new',
    },
  )
  return { start, end }
}

export function chatHeaderCommand(
  event: WmHeaderEvent,
): ChatHeaderCommand | null {
  const toggled = event.kind === 'toggle'
  const clicked = event.kind === 'click'
  if (event.id === 'sidebar' && toggled) return { kind: 'sidebar' }
  if (event.id === 'new-conversation' && clicked) return { kind: 'newContact' }
  if (event.id === 'new-session' && clicked) return { kind: 'newSession' }
  if (event.id === 'history' && toggled) return { kind: 'history' }
  if (event.id === 'transcript' && toggled) return { kind: 'transcript' }
  return null
}
