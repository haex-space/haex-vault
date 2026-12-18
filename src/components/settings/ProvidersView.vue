<script setup lang="ts">
/**
 * "Anbieter" (spec 121 US1): every provider is one menu row: the CLI vendors (Claude Code, Codex,
 * Abacus AI) this device can run, the OpenAI-compatible endpoints, and the local models. A click
 * opens the provider's view, where everything about it is done; a row carries no action. The
 * group below the list adds a provider (stage F): a vendor not connected yet, or an endpoint.
 */
import { toast } from 'vue-sonner'
import { CLI_TOOL_VENDORS, usable } from '~/lib/cli-tools'
import {
  endpointState,
  providerListEntries,
  vendorState,
} from '~/lib/providers/rowState'
import { OPENAI_COMPATIBLE } from '~/lib/models/servers'
import type { DelegateVendor, Provider } from '~/composables/useProviders'

const { t } = useI18n()
const { errString } = useErrorString()
const { capabilities } = useDeviceCapabilities()
const { listAsync, listModelsAsync, unverifiedApprovalsAsync } = useProviders()
const cliTools = useCliTools()
const setEnabled = useActionOrThrow('settings.provider.setEnabled')
const switching = ref<string | null>(null)

const providers = ref<Provider[]>([])
const modelCounts = ref<Record<string, number>>({})
const unverified = ref<DelegateVendor[]>([])
const loading = ref(true)

function stored(vendor: string): Provider | undefined {
  return providers.value.find(
    (p) => p.kind === 'cli_delegate' && p.adapter === vendor,
  )
}

const delegatesBlocked = computed(
  () => capabilities.value?.cliDelegates === false,
)

const entries = computed(() =>
  providerListEntries({
    vendors: CLI_TOOL_VENDORS,
    vendorListed: (vendor) =>
      Boolean(cliTools.statusOf(vendor)) ||
      Boolean(stored(vendor)) ||
      (cliTools.statusFailed.value && !delegatesBlocked.value),
    endpoints: providers.value
      .filter((p) => p.adapter === OPENAI_COMPATIBLE)
      .map((p) => ({ id: p.id, name: p.name })),
  }),
)

/** The vendors the list shows, in list order: what the "Add provider" row may offer. */
const vendorKeys = computed(() =>
  entries.value.flatMap((entry) =>
    entry.kind === 'vendor' ? [entry.key] : [],
  ),
)

function vendorFacts(vendor: string) {
  const status = cliTools.statusOf(vendor)
  return vendorState({
    status,
    progress: cliTools.progress[vendor],
    enabled: stored(vendor)?.enabled,
    connected: Boolean(stored(vendor)?.hasCredentials),
    connecting: false,
    approvalsUnverified:
      unverified.value.includes(vendor as DelegateVendor) &&
      status !== undefined &&
      usable(status),
  })
}

function endpointFacts(id: string) {
  const provider = providers.value.find((p) => p.id === id)
  return endpointState({
    enabled: provider?.enabled,
    baseUrl: provider?.baseUrl ?? null,
    modelCount: modelCounts.value[id] ?? 0,
  })
}

/** The name of a vendor's row: the one the person chose, else the vendor's. */
function vendorTitle(vendor: string): string {
  return (
    stored(vendor)?.displayName?.trim() || t(`chat.model.delegate.${vendor}`)
  )
}

/** The switch of a row: the new state is the feedback; a failure is a toast and the switch returns. */
async function toggleAsync(providerId: string, enabled: boolean) {
  switching.value = providerId
  try {
    await setEnabled({ providerId, enabled })
  } catch (error) {
    toast.error(errString(error))
  } finally {
    switching.value = null
    await reloadAsync()
  }
}

async function reloadAsync() {
  try {
    providers.value = await listAsync()
    const counts: Record<string, number> = {}
    await Promise.all(
      providers.value
        .filter((p) => p.adapter === OPENAI_COMPATIBLE)
        .map(async (p) => {
          counts[p.id] = (await listModelsAsync(p.id)).length
        }),
    )
    modelCounts.value = counts
  } catch (error) {
    toast.error(`${t('errors.prefLoadFailed')}: ${errString(error)}`, {
      id: 'providers-load',
    })
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  void cliTools.startAsync()
  await reloadAsync()
  try {
    unverified.value = await unverifiedApprovalsAsync()
  } catch {
    unverified.value = []
  }
})
onVaultTablesChanged(['providers', 'models'], reloadAsync)
onBeforeUnmount(() => cliTools.stop())
</script>

<template>
  <div class="flex flex-col gap-6" data-testid="settings-providers">
    <SettingsNotOnThisDevice v-if="delegatesBlocked" />
    <div v-if="loading" class="text-sm text-muted-foreground">
      {{ t('onboarding.wizard.loadingDeviceInfo') }}
    </div>
    <SettingsGroup v-else>
      <template v-for="entry in entries" :key="`${entry.kind}:${entry.key}`">
        <SettingsProviderRow
          v-if="entry.kind === 'vendor'"
          :vendor="entry.key"
          :title="vendorTitle(entry.key)"
          :state="vendorFacts(entry.key)"
          :to="`/ai/providers/${entry.key}`"
          :provider-id="stored(entry.key)?.id"
          :enabled="stored(entry.key)?.enabled"
          :switching="switching === stored(entry.key)?.id"
          @toggle="(on: boolean) => toggleAsync(stored(entry.key)!.id, on)"
          :data-testid="`settings-row-cli-tool-${entry.key}`"
        />
        <SettingsProviderRow
          v-else-if="entry.kind === 'endpoint'"
          vendor="endpoint"
          :title="entry.name"
          :state="endpointFacts(entry.key)"
          :to="`/ai/providers/${entry.key}`"
          :provider-id="entry.key"
          :enabled="providers.find((p) => p.id === entry.key)?.enabled"
          :switching="switching === entry.key"
          @toggle="(on: boolean) => toggleAsync(entry.key, on)"
          data-testid="model-server-row"
        />
        <SettingsRow
          v-else
          icon="lucide:cpu"
          :title="t('settings.locations.ai.local.title')"
          :description="t('settings.locations.ai.local.description')"
          to="/ai/local"
          data-testid="provider-row-local"
        />
      </template>
    </SettingsGroup>
    <SettingsProviderAddSection
      v-if="!loading"
      :vendors="vendorKeys"
      :connected="(vendor: string) => Boolean(stored(vendor)?.hasCredentials)"
      :vendor-title="vendorTitle"
    />
  </div>
</template>
