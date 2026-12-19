// The settings actions every provider has in its view (spec 121 US1, US2): switch it on or off and
// give it a name of the person's own. Neither touches a key, a model, a grant or a membership.
// Part of `SETTINGS_SERVER_ACTIONS` (and so of `SETTINGS_ACTIONS`); handlers in
// `stores/settingsActionHandlers.ts`. Pure, relative `.ts` imports only.
import type { ActionDefinition, JsonSchema } from './types.ts'

const DONE: JsonSchema = {
  type: 'object',
  properties: { done: { type: 'boolean' } },
}

function provider(
  spec: Pick<ActionDefinition, 'id' | 'description' | 'input'> &
    Partial<Pick<ActionDefinition, 'result'>>,
): ActionDefinition {
  return {
    titleKey: `actions.${spec.id}`,
    target: 'none',
    scope: 'settings.models',
    agentCallable: true,
    binding: 'global',
    result: DONE,
    effect: 'write',
    ...spec,
  }
}

export const SETTINGS_PROVIDER_ACTIONS: readonly ActionDefinition[] = [
  provider({
    id: 'settings.provider.setEnabled',
    description:
      'Switch a provider on or off. A provider that is off is not offered to the chat, the model picker, extension grants or agents, and is not started or contacted; its sign-in or address, models, grants and profile are kept.',
    input: {
      type: 'object',
      properties: {
        providerId: { type: 'string' },
        enabled: { type: 'boolean' },
      },
      required: ['providerId', 'enabled'],
    },
  }),
  provider({
    id: 'settings.provider.setDisplayName',
    description:
      'Set the name a provider is shown under, at most 80 characters; an empty name clears it and the provider is shown under the name it was given. The provider keeps its id.',
    input: {
      type: 'object',
      properties: {
        providerId: { type: 'string' },
        displayName: { type: 'string' },
      },
      required: ['providerId', 'displayName'],
    },
  }),
  provider({
    id: 'settings.provider.setModelsHidden',
    description:
      "Hide or show models of one provider. A hidden model stays in the provider's list and is offered nowhere: not in the model picker or its search, not to extensions, not to agents; a chat that already uses it keeps working. A refresh does not bring it back.",
    input: {
      type: 'object',
      properties: {
        providerId: { type: 'string' },
        modelIds: { type: 'array', items: { type: 'string' } },
        hidden: { type: 'boolean' },
      },
      required: ['providerId', 'modelIds', 'hidden'],
    },
  }),
  {
    ...provider({
      id: 'settings.provider.addModel',
      description:
        'Add a model to a model server or subscription provider by the identifier the provider knows it under, with an optional name. The identifier must not be listed already. User only.',
      input: {
        type: 'object',
        properties: {
          providerId: { type: 'string' },
          modelId: { type: 'string' },
          name: { type: 'string' },
        },
        required: ['providerId', 'modelId'],
      },
      // The handler answers with the id of the new row; a result the schema does not declare fails.
      result: {
        type: 'object',
        properties: { modelId: { type: 'string' } },
        required: ['modelId'],
      },
    }),
    scope: 'guardrails',
    agentCallable: false,
  },
  {
    ...provider({
      id: 'settings.provider.renameModel',
      description: 'Rename a model the person added. User only.',
      input: {
        type: 'object',
        properties: { modelId: { type: 'string' }, name: { type: 'string' } },
        required: ['modelId', 'name'],
      },
    }),
    scope: 'guardrails',
    agentCallable: false,
  },
  {
    ...provider({
      id: 'settings.provider.removeModel',
      description:
        'Remove a model the person added, also from the favorites. A model the provider lists cannot be removed, only hidden. User only.',
      input: {
        type: 'object',
        properties: { modelId: { type: 'string' } },
        required: ['modelId'],
      },
    }),
    scope: 'guardrails',
    agentCallable: false,
    effect: 'destructive',
  },
  {
    ...provider({
      id: 'settings.provider.signOut',
      description:
        'Sign a subscription provider (claude, codex, abacusai) out: its stored credentials and cached models are removed, and so is everything that refers to them (grants to extensions, memberships of its models in agent profiles, default-model entries, chat favorites); the provider and its program stay. Refused while a request or a sign-in of the vendor runs. User only.',
      input: {
        type: 'object',
        properties: {
          vendor: { type: 'string', enum: ['claude', 'codex', 'abacusai'] },
        },
        required: ['vendor'],
      },
    }),
    scope: 'guardrails',
    agentCallable: false,
  },
  {
    ...provider({
      id: 'settings.provider.setConnection',
      description:
        'Change the address and/or the access key of an OpenAI-compatible model server and read its models again. The key is write-only: it is never returned. A failed read keeps the models read before and is reported as refreshError. User only.',
      input: {
        type: 'object',
        properties: {
          providerId: { type: 'string' },
          baseUrl: { type: 'string' },
          apiKey: { type: 'string' },
          clearKey: {
            type: 'boolean',
            description: 'Remove the stored key; not with apiKey.',
          },
        },
        required: ['providerId'],
      },
      result: {
        type: 'object',
        properties: {
          modelCount: {
            type: 'integer',
            description: 'Absent when the models could not be read.',
          },
          refreshError: {
            type: 'string',
            description:
              'Why the models could not be read; the change is kept.',
          },
        },
      },
    }),
    scope: 'guardrails',
    agentCallable: false,
  },
]
