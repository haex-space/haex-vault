// The settings actions of "Daten auf diesem Gerät" (spec 112, FR-009): a person deletes one kind of
// device-local data, or every kind that may be deleted. Guardrails, so no agent calls them: the data
// is gone for good, and an agent that could delete the log of its own actions could hide what it
// did. The backend refuses a protected or unknown id before any deletion code runs. Listed in
// `catalog.ts`; the handlers are in `stores/localDataActionHandlers.ts`. Pure, relative `.ts`
// imports only.
import type { ActionDefinition } from './types.ts'

export const LOCAL_DATA_ACTIONS: readonly ActionDefinition[] = [
  {
    id: 'settings.localData.clear',
    titleKey: 'actions.settings.localData.clear',
    description:
      'Delete one kind of data that stays on this device, for good. Answers what was freed and what was left.',
    input: {
      type: 'object',
      properties: {
        kindId: {
          type: 'string',
          description:
            'The id of a kind that the list of local data marks as clearable or at own risk.',
        },
        acknowledgeRisk: {
          type: 'boolean',
          description:
            "True only after the person ticked the warning of an at-own-risk kind (an extension's data its author did not declare safe to delete). Without it such a kind is refused.",
        },
      },
      required: ['kindId'],
    },
    effect: 'destructive',
    result: { type: 'object' },
    target: 'none',
    scope: 'guardrails',
    agentCallable: false,
    binding: 'global',
  },
  {
    id: 'settings.localData.clearAll',
    titleKey: 'actions.settings.localData.clearAll',
    description:
      'Delete every kind of data that stays on this device and may be deleted, for good. Answers one report per kind: what was freed and what was left.',
    input: {
      type: 'object',
      properties: {
        kindIds: {
          type: 'array',
          items: { type: 'string' },
          description:
            'The ids of the kinds listed in the confirmation as clearable.',
        },
        includeShared: {
          type: 'boolean',
          description:
            'Also delete the kinds that every vault of this device shares. Without it only the kinds of this vault go.',
        },
      },
      required: ['kindIds'],
    },
    effect: 'destructive',
    result: { type: 'array' },
    target: 'none',
    scope: 'guardrails',
    agentCallable: false,
    binding: 'global',
  },
]
