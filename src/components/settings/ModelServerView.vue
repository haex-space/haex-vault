<script setup lang="ts">
/**
 * One model server (spec 055 US5, T056; spec 121 US3): its status with refresh and removal, the
 * display name, the address and the key (`provider/EndpointStatusSection`), then its models
 * (`provider/ModelsList`): which are offered, the favorites, and per model what its `/models`
 * answer does not say (055 FR-019). "Modelle neu lesen" asks the server again; "Entfernen"
 * removes the server. Writes run the catalog actions.
 */
import { toast } from 'vue-sonner'
import type { Provider, ProviderModel } from '~/composables/useProviders'
import { OPENAI_COMPATIBLE } from '~/lib/models/servers'

const { t } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const { listAsync, listModelsAsync } = useProviders()
const refreshModels = useActionOrThrow('settings.delegate.refreshModels')
const removeServer = useActionOrThrow('settings.servers.remove')

const providerId = computed(() => String(router.route.params.providerId ?? ''))
const server = ref<Provider | null>(null)
const models = ref<ProviderModel[]>([])
const loaded = ref(false)
const refreshing = ref(false)

async function reloadAsync() {
  try {
    server.value =
      (await listAsync()).find(
        (p) => p.id === providerId.value && p.adapter === OPENAI_COMPATIBLE,
      ) ?? null
    models.value = server.value ? await listModelsAsync(server.value.id) : []
  } catch (error) {
    toast.error(errString(error))
  } finally {
    loaded.value = true
  }
}

async function refreshAsync() {
  if (!server.value) return
  refreshing.value = true
  try {
    await refreshModels({ providerId: server.value.id })
  } catch (error) {
    toast.error(errString(error))
  }
  await reloadAsync()
  refreshing.value = false
}

async function removeAsync() {
  if (!server.value) return
  try {
    await removeServer({ providerId: server.value.id })
    await router.push('/ai/providers')
  } catch (error) {
    toast.error(errString(error))
  }
}

onMounted(reloadAsync)
onVaultTablesChanged(['providers', 'models', 'preferences'], reloadAsync)
</script>

<template>
  <section class="flex flex-col gap-6" data-testid="model-server">
    <p
      v-if="loaded && !server"
      class="px-1 text-sm text-muted-foreground"
      data-testid="model-server-missing"
    >
      {{ t('settings.modelServers.missing') }}
    </p>
    <template v-if="server">
      <SettingsProviderEndpointStatusSection
        :server="server"
        :model-count="models.length"
        :refreshing="refreshing"
        @refresh="refreshAsync"
        @remove="removeAsync"
      />

      <SettingsProviderModelsList
        :provider-id="server.id"
        :hook="server.id"
        :models="models"
        endpoint
        @changed="reloadAsync"
      />
    </template>
  </section>
</template>
