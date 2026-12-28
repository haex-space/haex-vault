<script setup lang="ts">
/**
 * One run of the self-test on the page (spec 111, T035): the suites and their checks, start and
 * stop, and the results as `selftest://progress` delivers them, then the environment the report
 * names. Text only, no raw HTML. The backend refuses a run the gate does not allow; the button is off
 * for the same reasons, so a person sees why. The window checks of a run are answered by the
 * window itself (`plugins/selftestWindow.client.ts`), not by this page.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { ProgressEvent } from '@bindings/ProgressEvent'
import type { Report } from '@bindings/Report'
import type { ReportResult } from '@bindings/ReportResult'
import type { SelfTestStatus } from '@bindings/SelfTestStatus'
import type { StartedRun } from '@bindings/StartedRun'
import type { StateEvent } from '@bindings/StateEvent'
import type { SuiteInfo } from '@bindings/SuiteInfo'
import { formatKindSize } from '~/lib/localData'
import {
  applyProgress,
  applyState,
  countsOf,
  isRunning,
  outcomeIcon,
  outcomeKey,
  rowsOf,
  startBlockKey,
  startBlockOf,
  suiteOf,
  verdictOf,
} from '~/lib/selftest'

const props = defineProps<{ status: SelfTestStatus }>()
const emit = defineEmits<{ started: []; ended: [] }>()

const { t } = useI18n()
const { errString } = useErrorString()

const suites = ref<SuiteInfo[]>([])
const chosen = ref<string[]>([])
const selectedSuites = ref<string[]>([])
const runId = ref<string | null>(null)
const state = ref<string | null>(null)
const results = ref<readonly ReportResult[]>([])
const report = ref<Report | null>(null)
const starting = ref(false)
const stopping = ref(false)
let disposed = false
const unlisten: UnlistenFn[] = []

const running = computed(() => starting.value || isRunning(state.value))
const block = computed(() => startBlockOf(props.status, running.value))
// A restored run knows its suites only by their results, so one that reports later counts too.
const rows = computed(() => {
  const shown = new Set([
    ...selectedSuites.value,
    ...results.value.map(suiteOf),
  ])
  return rowsOf(
    suites.value.filter((suite) => shown.has(suite.id)),
    results.value,
  )
})
const counts = computed(() => countsOf(results.value))
const verdict = computed(() =>
  state.value && !isRunning(state.value)
    ? verdictOf(counts.value, state.value)
    : null,
)
const environment = computed(() => {
  const env = report.value?.environment
  if (!env) return []
  const rows = [
    ['os', `${env.os} ${env.osVersion}`],
    ['arch', env.arch],
    ['webView', `${env.webView} ${env.webViewVersion}`],
    ['appVersion', env.appVersion],
    ['memory', formatKindSize(env.memoryBytes)],
    ['free', formatKindSize(env.freeBytes)],
    [
      'reference',
      env.referenceDevice
        ? t('settings.selfTest.run.yes')
        : t('settings.selfTest.run.no'),
    ],
  ] as const
  return rows.map(([id, value]) => ({ id, value }))
})

/** The title of a suite: the name an extension gives it, the id for the app's. */
function titleOf(id: string): string {
  return suites.value.find((suite) => suite.id === id)?.name ?? id
}

function descriptionOf(suite: SuiteInfo): string {
  return suite.extension === null
    ? suite.checks.map((check) => check.name).join(', ')
    : t('settings.selfTest.run.fromExtension', { title: suite.extension })
}

function toggle(id: string, on: boolean) {
  chosen.value = on
    ? [...chosen.value, id]
    : chosen.value.filter((candidate) => candidate !== id)
}

/** The test extensions installed now, and those the listed suites were read with. */
const extensionIds = computed(() =>
  props.status.testExtensions?.map((ext) => ext.id).join(','),
)
let loadedIds: string | undefined

async function loadSuitesAsync() {
  const ids = extensionIds.value
  try {
    suites.value = await invoke<SuiteInfo[]>('selftest_suites')
    loadedIds = ids
    chosen.value = suites.value.map((suite) => suite.id)
  } catch (error: unknown) {
    toast.error(`${t('settings.selfTest.run.loadFailed')}: ${errString(error)}`)
  }
}

// An installed or removed test extension changes the suites on offer; during a run the list stays
// and is read again when the run ends.
watch([extensionIds, running], ([ids, busy]) => {
  if (!busy && ids !== loadedIds) void loadSuitesAsync()
})

async function startAsync() {
  if (running.value || block.value !== null || chosen.value.length === 0) return
  starting.value = true
  report.value = null
  results.value = []
  state.value = null
  runId.value = null
  selectedSuites.value = [...chosen.value]
  emit('started')
  try {
    const started = await invoke<StartedRun>('selftest_start', {
      suites: selectedSuites.value,
    })
    runId.value = started.runId
    // The state event may have come before the answer; it only moves it on.
    state.value ??= 'running'
  } catch (error: unknown) {
    toast.error(
      `${t('settings.selfTest.run.startFailed')}: ${errString(error)}`,
    )
    emit('ended')
  } finally {
    starting.value = false
  }
}

async function stopAsync() {
  if (stopping.value || !isRunning(state.value)) return
  stopping.value = true
  try {
    await invoke('selftest_stop')
  } catch (error: unknown) {
    toast.error(errString(error))
    stopping.value = false
  }
}

/** The report is the truth about a finished run: it replaces what the events delivered and brings
 * the environment. */
async function finishAsync(id: string) {
  try {
    const finished = await invoke<Report>('selftest_run', { runId: id })
    if (disposed || runId.value !== id) return
    report.value = finished
    results.value = finished.results
  } catch (error: unknown) {
    if (!disposed && runId.value === id) toast.error(errString(error))
  } finally {
    if (!disposed && runId.value === id) {
      stopping.value = false
      emit('ended')
    }
  }
}

/** Restore an active run when the user returns to this page, including a run that ended meanwhile. */
async function restoreAsync(id: string) {
  try {
    const restored = await invoke<Report>('selftest_run', { runId: id })
    if (disposed || runId.value !== id) return
    report.value = restored
    results.value = restored.results
    selectedSuites.value = [...new Set(restored.results.map(suiteOf))]
    state.value = restored.state
    if (!isRunning(restored.state)) emit('ended')
  } catch (error: unknown) {
    if (!disposed && runId.value === id) toast.error(errString(error))
  }
}

/** A run started here may report before `selftest_start` has answered: follow the event's run. */
function adopt(id: string) {
  if (runId.value === null && starting.value) runId.value = id
}

function onProgress(event: ProgressEvent) {
  adopt(event.runId)
  results.value = applyProgress(results.value, runId.value, event)
}

function onState(event: StateEvent) {
  adopt(event.runId)
  state.value = applyState(state.value, runId.value, event)
  if (event.runId === runId.value && !isRunning(event.state)) {
    void finishAsync(event.runId)
  }
}

function track(stop: UnlistenFn) {
  if (disposed) stop()
  else unlisten.push(stop)
}

onMounted(() => {
  void loadSuitesAsync()
  void Promise.all([
    listen<ProgressEvent>('selftest://progress', (e) =>
      onProgress(e.payload),
    ).then(track),
    listen<StateEvent>('selftest://state', (e) => onState(e.payload)).then(
      track,
    ),
  ])
    .then(() => {
      const activeRun = props.status.activeRun
      if (activeRun === null) return
      runId.value = activeRun
      state.value = 'running'
      emit('started')
      void restoreAsync(activeRun)
    })
    .catch(() => undefined)
})

onBeforeUnmount(() => {
  disposed = true
  for (const stop of unlisten) stop()
})
</script>

<template>
  <SettingsGroup :label="t('settings.selfTest.run.suites')">
    <li
      v-if="suites.length === 0"
      class="px-4 py-3 text-sm text-muted-foreground"
      data-testid="selftest-no-suites"
    >
      {{ t('settings.selfTest.run.noSuites') }}
    </li>
    <SettingsRow
      v-for="suite in suites"
      :key="suite.id"
      :title="suite.name ?? suite.id"
      :description="descriptionOf(suite)"
      :label-for="`selftest-suite-${suite.id}`"
      :data-testid="`selftest-suite-row-${suite.id}`"
    >
      <ShadcnCheckbox
        :id="`selftest-suite-${suite.id}`"
        :model-value="chosen.includes(suite.id)"
        :disabled="running"
        :data-testid="`selftest-suite-${suite.id}`"
        @update:model-value="toggle(suite.id, $event === true)"
      />
    </SettingsRow>
  </SettingsGroup>

  <div class="flex flex-col gap-2">
    <div class="flex flex-wrap items-center justify-end gap-2">
      <UiButton
        v-if="isRunning(state)"
        variant="outline"
        :disabled="stopping"
        data-testid="selftest-stop"
        @click="stopAsync"
      >
        <Icon name="lucide:square" class="size-4" />
        {{ t('settings.selfTest.run.stop') }}
      </UiButton>
      <UiButton
        :loading="running"
        :disabled="running || block !== null || chosen.length === 0"
        data-testid="selftest-start"
        @click="startAsync"
      >
        <Icon name="lucide:play" class="size-4" />
        {{ t('settings.selfTest.run.start') }}
      </UiButton>
    </div>
    <p
      v-if="block !== null && block !== 'running'"
      class="px-1 text-sm text-muted-foreground"
      role="status"
      data-testid="selftest-blocked"
      :data-reason="block"
    >
      {{ t(startBlockKey(block)) }}
    </p>
    <p
      v-if="stopping"
      class="px-1 text-sm text-muted-foreground"
      role="status"
      data-testid="selftest-stopping"
    >
      {{ t('settings.selfTest.run.stopping') }}
    </p>
  </div>

  <SettingsGroup
    v-if="runId !== null"
    :label="t('settings.selfTest.run.results')"
    data-testid="selftest-results"
    :data-state="state ?? ''"
  >
    <template v-for="suite in rows" :key="suite.id">
      <li
        class="px-4 pt-3 text-xs font-semibold uppercase text-muted-foreground"
        :data-testid="`selftest-suite-title-${suite.id}`"
      >
        {{ titleOf(suite.id) }}
      </li>
      <SettingsRow
        v-for="row in suite.rows"
        :key="`${row.result?.source ?? 'app'}/${row.suite}/${row.checkId}`"
        :title="row.name"
        :description="row.result?.detail ?? row.result?.tried ?? undefined"
        :data-testid="`selftest-result-${row.suite}-${row.checkId}`"
        :data-outcome="row.status"
      >
        <span class="flex items-center gap-2 text-sm">
          <Icon :name="outcomeIcon(row.status)" class="size-4" />
          {{ t(outcomeKey(row.status)) }}
          <span
            v-if="row.result?.value !== null && row.result?.value !== undefined"
            class="tabular-nums text-muted-foreground"
          >
            {{ row.result.value }} {{ row.result.unit ?? '' }}
          </span>
        </span>
      </SettingsRow>
    </template>
    <li class="px-4 py-3 text-sm" role="status" data-testid="selftest-summary">
      {{ t('settings.selfTest.run.summary', counts) }}
      <template v-if="verdict">
        <br />
        <span data-testid="selftest-verdict" :data-verdict="verdict">
          {{ t(`settings.selfTest.run.verdict.${verdict}`) }}
        </span>
      </template>
    </li>
  </SettingsGroup>

  <SettingsGroup
    v-if="environment.length > 0"
    :label="t('settings.selfTest.run.environment')"
    data-testid="selftest-environment"
  >
    <SettingsRow
      v-for="entry in environment"
      :key="entry.id"
      :title="t(`settings.selfTest.run.environmentRows.${entry.id}`)"
    >
      <span class="tabular-nums">{{ entry.value }}</span>
    </SettingsRow>
  </SettingsGroup>
</template>
