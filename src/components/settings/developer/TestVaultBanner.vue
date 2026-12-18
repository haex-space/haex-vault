<script setup lang="ts">
/**
 * Names a test vault (spec 111, FR-005, T018) in every window of the open vault, so nobody takes
 * one for a vault with real content. The published test vault and a vault the person declared each
 * have their text; an ordinary vault shows nothing. Text only, no raw HTML.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { SelfTestStatus } from '@bindings/SelfTestStatus'
import { bannerOf } from '~/lib/selftest'

const { t } = useI18n()

const kind = ref<ReturnType<typeof bannerOf>>(null)
let unlisten: UnlistenFn | undefined
let revision = 0

async function readAsync() {
  const readRevision = revision
  try {
    const status = await invoke<SelfTestStatus>('selftest_status')
    if (readRevision === revision) kind.value = bannerOf(status)
  } catch {
    // No vault open in this window yet, or the read failed: no banner is the safe answer.
    if (readRevision === revision) kind.value = null
  }
}

onMounted(async () => {
  unlisten = await listen<SelfTestStatus>(
    'selftest-status-changed',
    (event) => {
      revision += 1
      kind.value = bannerOf(event.payload)
    },
  )
  await readAsync()
})
onUnmounted(() => unlisten?.())
</script>

<template>
  <div
    v-if="kind"
    class="pointer-events-none fixed inset-x-0 bottom-0 z-50 flex justify-center px-2 pb-1"
    data-testid="test-vault-banner"
    :data-kind="kind"
  >
    <span
      class="rounded-full bg-warning/20 px-3 py-0.5 text-xs font-medium text-foreground shadow"
    >
      {{ t(`settings.selfTest.banner.${kind}`) }}
    </span>
  </div>
</template>
