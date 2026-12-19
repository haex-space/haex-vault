import { toast } from 'vue-sonner'

/**
 * Changes an OpenAI-compatible endpoint's address or key (spec 121 FR-017) through the catalog
 * action, which reads the models again. A failed read is a toast that says the change was kept and
 * the earlier models stay; any other failure is a toast too. Resolves to whether the change was
 * stored, so the field that asked can reset itself when it was not.
 */
export function useEndpointConnection(getName: () => string) {
  const { t } = useI18n()
  const { errString } = useErrorString()
  const setConnection = useActionOrThrow('settings.provider.setConnection')

  async function changeAsync(change: {
    providerId: string
    baseUrl?: string
    apiKey?: string
    clearKey?: boolean
  }): Promise<boolean> {
    try {
      const result = (await setConnection(change)) as { refreshError?: string }
      if (result.refreshError !== undefined) {
        toast.error(
          t('settings.modelServers.changeReadFailed', {
            name: getName(),
            reason: result.refreshError,
          }),
        )
      }
      return true
    } catch (error) {
      toast.error(errString(error))
      return false
    }
  }

  return { changeAsync }
}
