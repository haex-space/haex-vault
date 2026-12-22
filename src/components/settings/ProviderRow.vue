<script setup lang="ts">
import { providerIcon } from '~/lib/models/providerIcon'
import type { RowState } from '~/lib/providers/rowState'

/**
 * One provider in the list of providers (spec 121 FR-001 to FR-005): a CLI vendor or an
 * OpenAI-compatible endpoint. The icon is the one of the model picker; the line says how the
 * provider stands (`SettingsProviderStateLine`). The row keeps its height in every state and
 * carries no control: a click opens the provider's view, where every action lives, the switch of
 * a stored provider (FR-013) included. A provider that is switched off says so in its state line.
 */
const props = defineProps<{
  /** The vendor key (`claude`, `codex`, `abacusai`), or `endpoint` for an OpenAI-compatible server. */
  vendor: string
  title: string
  state: RowState
  /** The location the row opens. */
  to: string
}>()

const icon = computed(() => {
  const found = providerIcon(props.vendor, props.title)
  return 'icon' in found ? found.icon : 'lucide:server'
})
</script>

<template>
  <SettingsRow :icon="icon" :title="title" :to="to">
    <template #description>
      <SettingsProviderStateLine :vendor="vendor" :state="state" />
    </template>
  </SettingsRow>
</template>
