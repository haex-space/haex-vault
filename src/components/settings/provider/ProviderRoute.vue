<script setup lang="ts">
import { toast } from 'vue-sonner'
import { isCliToolVendor } from '~/lib/cli-tools'
import type { Provider } from '~/composables/useProviders'

/**
 * The page of `ai.providers.provider` (spec 121 FR-026, spec 128 research R6): the location carries
 * one parameter. A vendor key opens the vendor without an account, where the program is installed
 * and a new account signs in; a provider id opens that account or that OpenAI-compatible endpoint.
 * An id that names nothing leads back to the list.
 */
const router = useTabRouter()
const { t } = useI18n()
const { errString } = useErrorString()
const { listAsync } = useProviders()
const providerId = computed(() => String(router.route.params.providerId ?? ''))

/** The stored provider the id names; `undefined` while it is read. */
const found = ref<Provider | null>()

watch(
  providerId,
  async (id) => {
    found.value = undefined
    if (!id || isCliToolVendor(id)) return
    let next: Provider | null = null
    try {
      next = (await listAsync()).find((p) => p.id === id) ?? null
    } catch (error) {
      if (providerId.value !== id) return
      // Which view the id needs is unknown: back to the list, where opening it reads again.
      toast.error(`${t('errors.prefLoadFailed')}: ${errString(error)}`)
      router.replace('/ai/providers')
      return
    }
    if (providerId.value !== id) return
    found.value = next
    if (!next) router.replace('/ai/providers')
  },
  { immediate: true },
)

const account = computed(() => {
  const provider = found.value
  return provider?.kind === 'cli_delegate' &&
    provider.adapter &&
    isCliToolVendor(provider.adapter)
    ? { id: provider.id, vendor: provider.adapter }
    : null
})
</script>

<template>
  <SettingsProviderVendorView
    v-if="isCliToolVendor(providerId)"
    :key="providerId"
    :vendor="providerId"
  />
  <SettingsProviderVendorView
    v-else-if="account"
    :key="account.id"
    :vendor="account.vendor"
    :account-id="account.id"
  />
  <SettingsModelServerView v-else-if="found !== undefined" :key="providerId" />
</template>
