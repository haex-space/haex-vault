// The sign-in, removal and program actions of the subscription vendors (specs 007, 121, 128). All are
// guardrails, so no agent can call them. Part of `SETTINGS_ACTIONS`; handlers in
// `stores/settingsProviderHandlers.ts`. Pure, relative `.ts` imports only.
import type { ActionDefinition, JsonSchema } from './types.ts'

const DONE: JsonSchema = {
  type: 'object',
  properties: { done: { type: 'boolean' } },
}
const VENDOR: JsonSchema = {
  type: 'string',
  enum: ['claude', 'codex', 'abacusai'],
}

function setting(
  spec: Pick<ActionDefinition, 'id' | 'description' | 'input'> &
    Partial<Pick<ActionDefinition, 'result'>>,
): ActionDefinition {
  return {
    titleKey: `actions.${spec.id}`,
    result: DONE,
    target: 'none',
    scope: 'guardrails',
    agentCallable: false,
    binding: 'global',
    effect: 'write',
    ...spec,
  }
}

export const SETTINGS_DELEGATE_ACTIONS: readonly ActionDefinition[] = [
  setting({
    id: 'settings.delegate.connectProvider',
    description: 'Start connecting a CLI delegate provider. User only.',
    input: {
      type: 'object',
      properties: {
        vendor: VENDOR,
        name: { type: 'string' },
        providerId: { type: 'string' },
        email: { type: 'string' },
      },
      required: ['vendor', 'name'],
    },
    result: {
      type: 'object',
      properties: { status: { type: 'string' } },
    },
  }),
  setting({
    id: 'settings.delegate.submitCode',
    description: 'Submit the code of a pending provider sign-in. User only.',
    input: {
      type: 'object',
      properties: { code: { type: 'string' } },
      required: ['code'],
    },
  }),
  setting({
    id: 'settings.delegate.remove',
    description:
      'Remove one subscription account: its sign-in and models go, the other accounts and the program stay. User only.',
    input: {
      type: 'object',
      properties: { providerId: { type: 'string' } },
      required: ['providerId'],
    },
  }),
  setting({
    id: 'settings.delegate.removeProgram',
    description:
      "Delete a subscription vendor's program from this vault. Its accounts stay and cannot be used on this device without it. User only.",
    input: {
      type: 'object',
      properties: { vendor: VENDOR },
      required: ['vendor'],
    },
  }),
]
