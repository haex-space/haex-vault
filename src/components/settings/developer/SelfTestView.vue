<script setup lang="ts">
/**
 * "Entwickler → Selbsttest" (spec 111, US1, US6): whether this vault is a test vault, the steps of a
 * first run, one run with its results, and the saved runs. The gate is the backend's; this page
 * reads its answer (`selftest_status`) and shows why a run cannot start. No catalog action exists for
 * any of this, so an agent cannot start a run (FR-010).
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import type { SelfTestStatus } from '@bindings/SelfTestStatus'

const { t } = useI18n()
const { errString } = useErrorString()

const status = ref<SelfTestStatus | null>(null)
const ended = ref(0)
const running = ref(false)
let disposed = false

async function readAsync() {
  try {
    const read = await invoke<SelfTestStatus>('selftest_status')
    if (!disposed) status.value = read
  } catch (error: unknown) {
    if (!disposed) {
      toast.error(
        `${t('settings.selfTest.run.loadFailed')}: ${errString(error)}`,
      )
    }
  }
}

/** A finished run frees the gate's "running" and adds a row to the saved runs. */
async function onEndedAsync() {
  running.value = false
  ended.value += 1
  await readAsync()
}

onMounted(readAsync)
onBeforeUnmount(() => {
  disposed = true
})
</script>

<template>
  <section class="flex flex-col gap-4" data-testid="selftest-view">
    <p class="px-1 text-sm text-muted-foreground">
      {{ t('settings.selfTest.intro') }}
    </p>
    <template v-if="status">
      <SettingsDeveloperDeclarationView
        :status="status"
        :running="running"
        @changed="status = $event"
      />
      <SettingsDeveloperGuideView />
      <SettingsDeveloperTestExtensionView
        :status="status"
        @installed="readAsync"
      />
      <SettingsDeveloperRunView
        :status="status"
        @started="running = true"
        @ended="onEndedAsync"
      />
      <SettingsDeveloperReportView
        :refresh-key="ended"
        :running="running || status.activeRun !== null"
      />
    </template>
  </section>
</template>
