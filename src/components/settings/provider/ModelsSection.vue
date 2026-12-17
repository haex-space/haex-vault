<script setup lang="ts">
import { toast } from 'vue-sonner'

/**
 * The "Models" group of a vendor's view (spec 121 FR-007): how many models the connected provider
 * offers and "Refresh models" (spec 012 FR-022). The list of the models with a switch each comes
 * with spec 121 stage E.
 */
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

const count = ref<number | null>(null)

async function loadAsync() {
  if (!props.providerId) {
    count.value = null
    return
  }
  try {
    count.value = (await listModelsAsync(props.providerId)).length
  } catch (error) {
    toast.error(errString(error), { id: `provider-models-${props.vendor}` })
  }
}

watch(() => props.providerId, loadAsync, { immediate: true })
onVaultTablesChanged(['models'], loadAsync)
</script>

<template>
  <SettingsGroup :label="t('settings.providers.view.models')">
    <SettingsRow
      icon="lucide:sparkles"
      :title="t('settings.providers.view.models')"
      :description="
        providerId
          ? t('settings.modelServers.models', count ?? 0)
          : t('settings.providers.view.modelsNeedConnect')
      "
      :data-testid="`provider-models-${vendor}`"
    >
      <UiButton
        v-if="providerId && runtimeReady"
        type="button"
        variant="outline"
        :disabled="refreshing"
        :data-testid="`cli-delegate-refresh-${vendor}`"
        @click="emit('refresh')"
      >
        {{
          refreshing
            ? t('settings.cliDelegate.refreshing')
            : t('settings.cliDelegate.refreshModels')
        }}
      </UiButton>
    </SettingsRow>
  </SettingsGroup>
</template>
