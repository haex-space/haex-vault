<script setup lang="ts">
/**
 * The "Models" part of a subscription provider's view (spec 121 FR-007, FR-020): while the provider
 * is not connected it says to connect first; once it is, the list of its models
 * (`ModelsList`) with "Refresh models" (spec 012 FR-022). Loads its own list and reloads when the
 * models, the providers or the preferences (hidden models, favorites) change.
 */
import { toast } from 'vue-sonner'
import type { ProviderModel } from '~/composables/useProviders'

const props = defineProps<{
  vendor: string
  providerId: string | null
  refreshing: boolean
  runtimeReady: boolean
}>()

const emit = defineEmits<{ refresh: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()
const { listModelsAsync } = useProviders()

const models = ref<ProviderModel[]>([])

async function loadAsync() {
  if (!props.providerId) {
    models.value = []
    return
  }
  try {
    models.value = await listModelsAsync(props.providerId)
  } catch (error) {
    toast.error(errString(error), { id: `provider-models-${props.vendor}` })
  }
}

watch(() => props.providerId, loadAsync, { immediate: true })
onVaultTablesChanged(['models', 'preferences'], loadAsync)
</script>

<template>
  <SettingsProviderModelsList
    v-if="providerId"
    :provider-id="providerId"
    :hook="vendor"
    :models="models"
    :endpoint="false"
    :refreshable="runtimeReady"
    :refreshing="refreshing"
    @changed="loadAsync"
    @refresh="emit('refresh')"
  />
  <SettingsGroup v-else :label="t('settings.providers.view.models')">
    <SettingsRow
      icon="lucide:sparkles"
      :title="t('settings.providers.view.models')"
      :description="t('settings.providers.view.modelsNeedConnect')"
      :data-testid="`provider-models-${vendor}`"
    />
  </SettingsGroup>
</template>
