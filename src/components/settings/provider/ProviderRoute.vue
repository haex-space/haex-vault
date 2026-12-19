<script setup lang="ts">
import { isCliToolVendor } from '~/lib/cli-tools'

/**
 * The page of `ai.providers.provider` (spec 121 FR-026, research R4): the location carries one
 * parameter, and it is either the key of a CLI vendor (a vendor has a view while it is not installed
 * and not connected, so it has no stored id) or the id of a stored OpenAI-compatible endpoint.
 */
const router = useTabRouter()
const providerId = computed(() => String(router.route.params.providerId ?? ''))
</script>

<template>
  <SettingsProviderVendorView
    v-if="isCliToolVendor(providerId)"
    :key="providerId"
    :vendor="providerId"
  />
  <SettingsModelServerView v-else :key="providerId" />
</template>
