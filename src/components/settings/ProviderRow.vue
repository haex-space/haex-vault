<script setup lang="ts">
import { providerIcon } from '~/lib/models/providerIcon'
import type { RowState } from '~/lib/providers/rowState'

/**
 * One provider in the list of providers (spec 121 FR-001 to FR-005): a CLI vendor or an
 * OpenAI-compatible endpoint. The icon is the one of the model picker; the line says how the
 * provider stands (`SettingsProviderStateLine`). The row keeps its height in every state and
 * carries no action: a click opens the provider's view, where every action lives. The one control
 * beside it is the switch of a stored provider (FR-013), outside the row's button; a vendor that
 * is not connected has no stored provider and so nothing to switch.
 */
const props = defineProps<{
  /** The vendor key (`claude`, `codex`, `abacusai`), or `endpoint` for an OpenAI-compatible server. */
  vendor: string
  title: string
  state: RowState
  /** The location the row opens. */
  to: string
  /** The stored provider the switch belongs to; none shows no switch. */
  providerId?: string | null
  enabled?: boolean
  switching?: boolean
}>()

const emit = defineEmits<{ toggle: [enabled: boolean] }>()

const { t } = useI18n()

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
    <template v-if="providerId" #trailing>
      <ShadcnSwitch
        :model-value="enabled !== false"
        :disabled="switching"
        :aria-label="t('settings.providers.view.enabled', { name: title })"
        :data-testid="`provider-switch-${providerId}`"
        @update:model-value="emit('toggle', $event === true)"
      />
    </template>
  </SettingsRow>
</template>
