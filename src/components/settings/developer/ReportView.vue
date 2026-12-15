<script setup lang="ts">
/**
 * The saved runs (spec 111, T036, FR-024): each with the space it takes in the vault file, saving
 * its report (the page says where the files are), deleting one run after a confirmation, and
 * deleting all of them through the device-local data kind `self-test` (spec 112). A deletion removes
 * the results from the vault file; the diagnostic log is not touched.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { LocalDataReport } from '@bindings/LocalDataReport'
import type { RunSummary } from '@bindings/RunSummary'
import type { SavedReport } from '@bindings/SavedReport'
import { formatKindSize } from '~/lib/localData'
import type { Action } from '~/lib/selftest'

const props = defineProps<{
  /** Changes whenever a run ended, so the list reads again. */
  refreshKey: number
  /** A run in progress holds the results; deleting waits. */
  running: boolean
}>()

const { t } = useI18n()
const { errString } = useErrorString()

const runs = ref<RunSummary[]>([])
const asking = ref<Action | null>(null)
const target = ref<string | null>(null)
const busy = ref(false)
const saving = ref<string | null>(null)
let disposed = false
let request = 0
let unlisten: UnlistenFn | null = null

const totalBytes = computed(() =>
  runs.value.reduce((sum, run) => sum + run.bytes, 0),
)

function whenOf(run: RunSummary): string {
  return new Date(run.startedAtMs).toLocaleString()
}

async function reloadAsync() {
  const current = ++request
  try {
    const loaded = await invoke<RunSummary[]>('selftest_runs')
    if (!disposed && current === request) runs.value = loaded
  } catch (error: unknown) {
    if (!disposed && current === request) toast.error(errString(error))
  }
}

async function saveAsync(run: RunSummary) {
  if (saving.value) return
  saving.value = run.runId
  try {
    const saved = await invoke<SavedReport>('selftest_report_save', {
      runId: run.runId,
    })
    toast.success(t('settings.selfTest.reports.saved', { path: saved.path }))
  } catch (error: unknown) {
    toast.error(
      `${t('settings.selfTest.reports.saveFailed')}: ${errString(error)}`,
    )
  } finally {
    saving.value = null
  }
}

function askDelete(run: RunSummary) {
  target.value = run.runId
  asking.value = 'deleteRun'
}

function askDeleteAll() {
  target.value = null
  asking.value = 'deleteAll'
}

async function confirmAsync() {
  const action = asking.value
  if (!action || busy.value) return
  busy.value = true
  try {
    const report =
      action === 'deleteRun' && target.value
        ? await invoke<LocalDataReport>('selftest_delete_run', {
            runId: target.value,
          })
        : await invoke<LocalDataReport>('local_data_clear', {
            kindId: 'self-test',
          })
    toast.success(
      t('settings.selfTest.reports.deleted', {
        size: formatKindSize(report.freedBytes),
      }),
    )
  } catch (error: unknown) {
    toast.error(
      `${t('settings.selfTest.reports.deleteFailed')}: ${errString(error)}`,
    )
  } finally {
    busy.value = false
    asking.value = null
    target.value = null
  }
  await reloadAsync()
}

watch(
  () => props.refreshKey,
  () => void reloadAsync(),
)

onMounted(() => {
  void reloadAsync()
  void listen('local-data://changed', () => void reloadAsync())
    .then((stop) => {
      if (disposed) stop()
      else unlisten = stop
    })
    .catch(() => undefined)
})

onBeforeUnmount(() => {
  disposed = true
  unlisten?.()
})
</script>

<template>
  <SettingsGroup
    :label="t('settings.selfTest.reports.title')"
    data-testid="selftest-reports"
  >
    <li
      v-if="runs.length === 0"
      class="px-4 py-3 text-sm text-muted-foreground"
      data-testid="selftest-reports-empty"
    >
      {{ t('settings.selfTest.reports.empty') }}
    </li>
    <SettingsRow
      v-for="run in runs"
      :key="run.runId"
      :title="whenOf(run)"
      :description="`${t(`settings.selfTest.reports.state.${run.state}`)} · ${t(`settings.selfTest.reports.kind.${run.vaultKind}`)} · ${t('settings.selfTest.reports.space', { size: formatKindSize(run.bytes) })}`"
      :data-testid="`selftest-run-${run.runId}`"
      :data-state="run.state"
    >
      <div class="flex gap-2">
        <UiButton
          size="sm"
          variant="outline"
          :disabled="running || saving !== null || run.state === 'running'"
          data-testid="selftest-run-save"
          @click="saveAsync(run)"
        >
          {{ t('settings.selfTest.reports.save') }}
        </UiButton>
        <UiButton
          size="sm"
          variant="outline"
          :disabled="running || busy || run.state === 'running'"
          data-testid="selftest-run-delete"
          @click="askDelete(run)"
        >
          {{ t('settings.selfTest.reports.delete') }}
        </UiButton>
      </div>
    </SettingsRow>
    <li
      v-if="runs.length > 0"
      class="flex flex-wrap items-center justify-between gap-2 px-4 py-3"
    >
      <span class="text-sm text-muted-foreground" data-testid="selftest-total">
        {{
          t('settings.selfTest.reports.total', {
            size: formatKindSize(totalBytes),
          })
        }}
      </span>
      <UiButton
        size="sm"
        variant="destructive"
        :disabled="running || busy"
        data-testid="selftest-delete-all"
        @click="askDeleteAll"
      >
        {{ t('settings.selfTest.reports.deleteAll') }}
      </UiButton>
    </li>
  </SettingsGroup>

  <SettingsDeveloperConfirmDialog
    :action="asking"
    :busy="busy"
    @confirm="confirmAsync"
    @cancel="asking = null"
  />
</template>
