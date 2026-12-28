<script setup lang="ts">
/**
 * What one call of an extension's backend may use on this device (spec 129, US3): run time and
 * memory. The fields show what applies; a value set here holds for this device only and can be
 * reset. Nothing is shown for an extension without a backend.
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { BackendLimitField } from '@bindings/BackendLimitField'
import type { BackendLimitsView } from '@bindings/BackendLimitsView'

const props = defineProps<{ extensionId: string }>()
const { t } = useI18n()
const { errString } = useErrorString()

/** Each field with the factor between what is typed and what is stored. */
const FIELDS: { key: BackendLimitField; unit: number }[] = [
  { key: 'wallClockMs', unit: 1000 },
  { key: 'memoryMib', unit: 1 },
]

const view = ref<BackendLimitsView | null>(null)
const draft = reactive<Partial<Record<BackendLimitField, string>>>({})
const busy = ref(false)

const shown = (key: BackendLimitField, unit: number) =>
  view.value ? String(view.value.effective[key] / unit) : ''

async function loadAsync() {
  try {
    view.value = await invoke<BackendLimitsView>(
      'extension_backend_limits_get',
      { extensionId: props.extensionId },
    )
  } catch (error) {
    toast.error(errString(error))
  }
  for (const { key, unit } of FIELDS) draft[key] = shown(key, unit)
}

async function changeAsync(command: string, args: Record<string, unknown>) {
  busy.value = true
  try {
    await invoke(command, { extensionId: props.extensionId, ...args })
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
  await loadAsync()
}

async function commitAsync(key: BackendLimitField, unit: number) {
  if (!view.value || busy.value) return
  const text = String(draft[key] ?? '').trim()
  const value = Number(text) * unit
  if (
    text === '' ||
    !Number.isSafeInteger(value) ||
    text === shown(key, unit)
  ) {
    draft[key] = shown(key, unit)
    return
  }
  await changeAsync('extension_backend_limits_set', {
    values: { [key]: value },
  })
}

onMounted(loadAsync)
</script>

<template>
  <SettingsGroup
    v-if="view?.hasBackend"
    :label="t('settings.extensions.backendLimits.title')"
  >
    <SettingsExtensionsExtensionLimitRow
      v-for="{ key, unit } in FIELDS"
      :key="key"
      v-model="draft[key]"
      :name="key"
      :title="t(`settings.extensions.backendLimits.${key}`)"
      :description="
        t('settings.extensions.limits.range', {
          min: (view.range[key][0] / unit).toLocaleString(),
          max: (view.range[key][1] / unit).toLocaleString(),
        })
      "
      :disabled="busy"
      :resettable="view.own[key] !== undefined"
      @commit="commitAsync(key, unit)"
      @reset="changeAsync('extension_backend_limits_reset', { field: key })"
    />
    <SettingsRow
      v-if="view.throttled"
      :title="
        t('settings.extensions.backendLimits.throttled', {
          mib: view.memoryCeilingMib.toLocaleString(),
        })
      "
      data-testid="extension-backend-limits-throttled"
    />
  </SettingsGroup>
</template>
