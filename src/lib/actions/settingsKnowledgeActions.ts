// The settings action of haex-brain's knowledge base (haex-brain T069): one set of settings for the
// whole vault. A guardrail: which sources the knowledge base may fetch from is the user's choice
// only (FR-028), so no agent can call it. The handler is in `stores/settingsActionHandlers.ts`.
// Pure, relative `.ts` imports only.
import type { ActionDefinition } from './types.ts'

export const KNOWLEDGE_ACTIONS: readonly ActionDefinition[] = [
  {
    id: 'settings.knowledge.set',
    titleKey: 'actions.settings.knowledge.set',
    description:
      'Set the knowledge base of the vault: the permitted sources it may fetch from (empty permits none), how often a rejected proposal may be revised, after how many days an archive report is stale, and the validity in days per claim type (an absent type follows the built-in policy). Answers the settings and the claim types with their default validity.',
    input: {
      type: 'object',
      properties: {
        base: {
          type: 'object',
          properties: {
            permittedSources: { type: 'array', items: { type: 'string' } },
            maxRevisionAttempts: { type: 'number' },
            archiveReportMaxAgeDays: { type: 'number' },
            freshness: { type: 'object' },
          },
          required: [
            'permittedSources',
            'maxRevisionAttempts',
            'archiveReportMaxAgeDays',
            'freshness',
          ],
        },
        settings: {
          type: 'object',
          properties: {
            permittedSources: { type: 'array', items: { type: 'string' } },
            maxRevisionAttempts: { type: 'number' },
            archiveReportMaxAgeDays: { type: 'number' },
            freshness: { type: 'object' },
          },
          required: [
            'permittedSources',
            'maxRevisionAttempts',
            'archiveReportMaxAgeDays',
            'freshness',
          ],
        },
      },
      required: ['base', 'settings'],
    },
    result: { type: 'object' },
    effect: 'write',
    target: 'none',
    scope: 'guardrails',
    agentCallable: false,
    binding: 'global',
  },
]
