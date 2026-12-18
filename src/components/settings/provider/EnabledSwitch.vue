<script setup lang="ts">
import { toast } from 'vue-sonner'

/**
 * The switch of a stored provider (spec 121 FR-013), the last control of the Status row of its
 * view, after the actions. The new state is the feedback; a failure is a toast and the switch
 * returns to what is stored. The list's row carries no control (operator, stage F): it only says
 * "switched off" in its state line.
 */
const props = defineProps<{
  providerId: string
  /** Absent or true means on. */
  enabled?: boolean
  /** The provider's name, for the switch's label. */
  name: string
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const setEnabled = useActionOrThrow('settings.provider.setEnabled')
const busy = ref(false)

async function toggleAsync(enabled: boolean) {
  busy.value = true
  try {
    await setEnabled({ providerId: props.providerId, enabled })
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <ShadcnSwitch
    :model-value="enabled !== false"
    :disabled="busy"
    :aria-label="t('settings.providers.view.enabled', { name })"
    :data-testid="`provider-switch-${providerId}`"
    @update:model-value="toggleAsync($event === true)"
  />
</template>
