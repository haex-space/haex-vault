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

  const words = (vendor: string) =>
    `${t(`chat.model.delegate.${vendor}`)} ${t(`settings.providers.search.vendor.${vendor}`)}`

  return computed(() => {
    const runs = capabilities.value?.cliDelegates !== false
    const accounts = runs
      ? providers.value.filter((p) => p.kind === 'cli_delegate' && p.adapter)
      : []
    return providerSearchEntries({
      vendors: runs
        ? CLI_TOOL_VENDORS.filter(
            (key) => !accounts.some((account) => account.adapter === key),
          ).map((key) => ({
            key,
            title: t(`chat.model.delegate.${key}`),
            keywords: words(key),
          }))
        : [],
      accounts: accounts.map((account) => ({
        id: account.id,
        title: account.name,
        keywords: words(String(account.adapter)),
      })),
      endpoints: providers.value
        .filter((p) => p.adapter === OPENAI_COMPATIBLE)
        .map((p) => ({ id: p.id, name: p.name })),
      endpointKeywords: t('settings.providers.search.endpoint'),
    })
  })
}
