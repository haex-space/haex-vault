import { CLI_TOOL_VENDORS } from '~/lib/cli-tools'
import { OPENAI_COMPATIBLE } from '~/lib/models/servers'
import {
  providerSearchEntries,
  type SearchExtra,
} from '~/lib/providers/searchEntries'
import type { Provider } from '~/composables/useProviders'

/**
 * The provider views as hits of the settings search (spec 121 US6): the vendors this device can
 * run and the stored endpoints by their names. Stays current while the vault changes; a failed
 * read only means the search finds no provider until the next change.
 */
export function useProviderSearchEntries(): ComputedRef<SearchExtra[]> {
  const { t } = useI18n()
  const { capabilities } = useDeviceCapabilities()
  const { listAsync } = useProviders()
  const providers = ref<Provider[]>([])

  async function loadAsync() {
    try {
      providers.value = await listAsync()
    } catch {
      providers.value = []
    }
  }

  onMounted(loadAsync)
  onVaultTablesChanged(['providers'], loadAsync)

  return computed(() =>
    providerSearchEntries({
      vendors:
        capabilities.value?.cliDelegates === false
          ? []
          : CLI_TOOL_VENDORS.map((key) => ({
              key,
              title:
                providers.value
                  .find((p) => p.kind === 'cli_delegate' && p.adapter === key)
                  ?.displayName?.trim() || t(`chat.model.delegate.${key}`),
              keywords: `${t(`chat.model.delegate.${key}`)} ${t(`settings.providers.search.vendor.${key}`)}`,
            })),
      endpoints: providers.value
        .filter((p) => p.adapter === OPENAI_COMPATIBLE)
        .map((p) => ({ id: p.id, name: p.name })),
      endpointKeywords: t('settings.providers.search.endpoint'),
    }),
  )
}
