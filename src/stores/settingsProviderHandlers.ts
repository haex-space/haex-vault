import { OPENAI_COMPATIBLE } from '~/lib/models/servers'
import { invoke } from '@tauri-apps/api/core'
import type { DelegateVendor, useProviders } from '~/composables/useProviders'
import type { useWindowManagerStore } from '~/stores/windowManager'

/**
 * The global handlers of the provider actions (`lib/actions/settingsServerActions.ts` and
 * `settingsProviderActions.ts`, specs 055 US5 and 121): the OpenAI-compatible servers, and what
 * every provider has in its view (switch, display name, sign out). Split from
 * `settingsActionHandlers.ts` to keep it under the file-size limit.
 */
export function registerSettingsProviderHandlers(
  on: ReturnType<typeof useWindowManagerStore>['registerGlobalActionHandler'],
  providers: ReturnType<typeof useProviders>,
): void {
  const done = { done: true }
  on('settings.servers.add', async ({ input }) => {
    const added = await providers.addAsync({
      kind: 'api_key',
      adapter: OPENAI_COMPATIBLE,
      name: String(input.name),
      baseUrl: String(input.baseUrl),
      apiKey: typeof input.apiKey === 'string' ? input.apiKey : undefined,
    })
    return {
      providerId: added.provider.id,
      ...(added.modelCount === null ? {} : { modelCount: added.modelCount }),
      ...(added.refreshError === null
        ? {}
        : { refreshError: added.refreshError }),
    }
  })
  on('settings.servers.remove', async ({ input }) => {
    const providerId = String(input.providerId)
    const provider = (await providers.listAsync()).find(
      (candidate) => candidate.id === providerId,
    )
    if (provider?.adapter !== OPENAI_COMPATIBLE) {
      throw new Error('the provider is not an OpenAI-compatible model server')
    }
    await providers.deleteAsync(providerId)
    return done
  })
  on('settings.provider.setEnabled', async ({ input }) => {
    await providers.setEnabledAsync(
      String(input.providerId),
      input.enabled === true,
    )
    return done
  })
  on('settings.provider.setDisplayName', async ({ input }) => {
    await providers.setDisplayNameAsync(
      String(input.providerId),
      typeof input.displayName === 'string' ? input.displayName : null,
    )
    return done
  })
  on('settings.provider.setConnection', async ({ input }) => {
    const changed = await providers.setConnectionAsync({
      providerId: String(input.providerId),
      baseUrl: typeof input.baseUrl === 'string' ? input.baseUrl : undefined,
      apiKey: typeof input.apiKey === 'string' ? input.apiKey : undefined,
      clearKey: input.clearKey === true,
    })
    return {
      ...(changed.modelCount === null
        ? {}
        : { modelCount: changed.modelCount }),
      ...(changed.refreshError === null
        ? {}
        : { refreshError: changed.refreshError }),
    }
  })
  on('settings.provider.setModelsHidden', async ({ input }) => {
    await providers.setModelsHiddenAsync(
      String(input.providerId),
      Array.isArray(input.modelIds) ? input.modelIds.map(String) : [],
      input.hidden === true,
    )
    return done
  })
  on('settings.provider.addModel', async ({ input }) => {
    const added = await providers.addModelAsync(
      String(input.providerId),
      String(input.modelId),
      typeof input.name === 'string' ? input.name : undefined,
    )
    return { modelId: added.id }
  })
  on('settings.provider.renameModel', async ({ input }) => {
    await providers.renameModelAsync(String(input.modelId), String(input.name))
    return done
  })
  on('settings.provider.removeModel', async ({ input }) => {
    await providers.removeModelAsync(String(input.modelId))
    return done
  })
  on('settings.provider.signOut', async ({ input }) => {
    await providers.signOutCliDelegateAsync(String(input.providerId))
    return done
  })
  on('settings.servers.setModelCapabilities', async ({ input }) => {
    await providers.setModelCapabilitiesAsync({
      modelId: String(input.modelId),
      acceptsImages:
        typeof input.acceptsImages === 'boolean'
          ? input.acceptsImages
          : undefined,
      effortLevels: Array.isArray(input.effortLevels)
        ? input.effortLevels.map(String)
        : undefined,
    })
    return done
  })
  on('settings.delegate.connectProvider', async ({ input }) => {
    const result = await providers.connectCliDelegateAsync({
      vendor: input.vendor as DelegateVendor,
      name: String(input.name),
      providerId:
        typeof input.providerId === 'string' ? input.providerId : undefined,
      email: typeof input.email === 'string' ? input.email : undefined,
    })
    return { status: result.status }
  })
  on('settings.delegate.submitCode', async ({ input }) => {
    await providers.submitCliDelegateCodeAsync({ code: String(input.code) })
    return done
  })
  on('settings.delegate.remove', async ({ input }) => {
    const providerId = String(input.providerId)
    const provider = (await providers.listAsync()).find(
      (candidate) => candidate.id === providerId,
    )
    if (provider?.kind !== 'cli_delegate') {
      throw new Error('the provider is not an account of a subscription')
    }
    await providers.deleteAsync(providerId)
    return done
  })
  on('settings.delegate.removeProgram', async ({ input }) => {
    // Refused while a request of the vendor runs.
    await invoke('cli_tools_remove', { vendor: String(input.vendor) })
    return done
  })
}
