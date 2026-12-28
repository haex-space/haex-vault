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
const loadFailed = ref(false)
let loadGeneration = 0

const shown = (key: BackendLimitField, unit: number) =>
  view.value ? String(view.value.effective[key] / unit) : ''

async function loadAsync() {
  const generation = ++loadGeneration
  const extensionId = props.extensionId
  view.value = null
  loadFailed.value = false
  try {
    const loaded = await invoke<BackendLimitsView>(
      'extension_backend_limits_get',
      { extensionId },
    )
    if (generation !== loadGeneration) return
    view.value = loaded
  } catch (error) {
    if (generation !== loadGeneration) return
    loadFailed.value = true
    toast.error(errString(error))
  }
  if (generation !== loadGeneration) return
  for (const { key, unit } of FIELDS) draft[key] = shown(key, unit)
}

async function changeAsync(command: string, args: Record<string, unknown>) {
  busy.value = true
  try {
    await invoke(command, { extensionId: props.extensionId, ...args })
  } catch (error) {
    toast.error(errString(error))
  }
  try {
    await loadAsync()
  } finally {
    busy.value = false
  }
}

/** What is typed, in the stored unit; `NaN` for what is no whole number of it. */
function typed(key: BackendLimitField, unit: number) {
  const exact = Number(String(draft[key] ?? '').trim()) * unit
  // 1.001 * 1000 is 1000.9999999999999.
  const whole = Math.round(exact)
  return Math.abs(exact - whole) < 1e-6 ? whole : NaN
}

const rangeText = (key: BackendLimitField, unit: number) =>
  t('settings.extensions.limits.range', {
    min: ((view.value?.range[key][0] ?? 0) / unit).toLocaleString(),
    max: ((view.value?.range[key][1] ?? 0) / unit).toLocaleString(),
  })

/** The range, under a field whose typed value is outside it. */
function inputError(key: BackendLimitField, unit: number) {
  const text = String(draft[key] ?? '').trim()
  // A value of another device above this one's ceiling is shown capped, so it is not typed here.
  if (!view.value || text === '' || text === shown(key, unit)) return undefined
  const [min, max] = view.value.range[key]
  const value = typed(key, unit)
  return value >= min && value <= max ? undefined : rangeText(key, unit)
}

async function commitAsync(key: BackendLimitField, unit: number) {
  if (!view.value || busy.value) return
  const text = String(draft[key] ?? '').trim()
  if (text === '' || text === shown(key, unit)) {
    draft[key] = shown(key, unit)
    return
  }
  // A wrong input stays in its field, with the range under it; nothing is saved.
  if (inputError(key, unit)) return
  const value = typed(key, unit)
  await changeAsync('extension_backend_limits_set', {
    values: { [key]: value },
  })
}

watch(() => props.extensionId, loadAsync, { immediate: true })
</script>

<template>
  <div v-if="loadFailed" class="flex items-center gap-2">
    <span>{{ t('settings.extensions.backendLimits.loadFailed') }}</span>
    <UiButton variant="ghost" size="sm" @click="loadAsync">
      {{ t('settings.extensions.limits.retry') }}
    </UiButton>
  </div>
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
      :description="rangeText(key, unit)"
      :error="inputError(key, unit)"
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
