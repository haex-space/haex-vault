// Seeing the screen (spec 126, contracts/desktop-tools.md). The tools run in Rust (`runner:
// 'native'`, src-tauri/src/desktop/look/executor.rs) for the built-in agent only; the window never
// runs them. Starting a session asks the user itself, which covers looking until it ends
// (`confirmsItself`). Listed in `catalog.ts`. Pure, relative `.ts` imports only.
import type { ActionDefinition } from './types.ts'

const SHARED = {
  result: { type: 'object' },
  target: 'none',
  scope: 'desktop.look',
  effect: 'read',
  agentCallable: true,
  runner: 'native',
  binding: 'global',
  confirmsItself: true,
} as const

export const DESKTOP_ACTIONS: readonly ActionDefinition[] = [
  {
    ...SHARED,
    id: 'desktop.session.start',
    titleKey: 'actions.desktop.sessionStart',
    description:
      'Ask the user to let you see the screen of this computer, in every program. Needed once before desktop.look. You cannot click or type there.',
    input: {
      type: 'object',
      properties: {
        purpose: {
          type: 'string',
          description:
            'What you want to see the screen for, in the words of the user.',
        },
      },
      required: ['purpose'],
    },
  },
  {
    ...SHARED,
    id: 'desktop.look',
    titleKey: 'actions.desktop.look',
    description:
      'Take a picture of the screen as it is now, after desktop.session.start. Answers "unchanged" when nothing changed since your last picture.',
    input: {
      type: 'object',
      properties: {
        always: {
          type: 'boolean',
          description: 'Send the picture even when nothing changed.',
        },
      },
    },
  },
  {
    ...SHARED,
    id: 'desktop.session.end',
    titleKey: 'actions.desktop.sessionEnd',
    description: 'Stop seeing the screen, as soon as you no longer need it.',
    input: { type: 'object', properties: {} },
  },
]

/** The catalog this device offers: only where an agent can see the screen (FR-021). */
export function forScreen(
  catalog: readonly ActionDefinition[],
  desktopControl: boolean,
): readonly ActionDefinition[] {
  return desktopControl
    ? catalog
    : catalog.filter((def) => !def.id.startsWith('desktop.'))
}
