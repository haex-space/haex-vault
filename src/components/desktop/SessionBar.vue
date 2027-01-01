<script setup lang="ts">
/**
 * Shows that an agent sees the screen and offers the stop (spec 126 FR-010, FR-011), over every
 * app of the window. After the user moved the pointer the agent sees nothing until "Continue".
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'
import { passwordDataShown } from '~/composables/usePasswordDataShown'
import { coveredForAgent } from '~/lib/desktop/cover'
import { useWindowManagerStore } from '~/stores/windowManager'

const { t } = useI18n()
const { errString } = useErrorString()
const { session } = useDesktopSession()

const wm = useWindowManagerStore()
const passwordsOpen = computed(
  () =>
    passwordDataShown.value ||
    wm.windows.some((w) => w.tabs.some((tab) => coveredForAgent(tab.appId))),
)

// The agent gets no picture until the cover over the passwords is painted, and none while a tab of
// a covered app or a question with password data is open. That one is open is said at once, before
// it is drawn; that none is only after the screen shows it.
watch(
  [session, passwordsOpen],
  ([now, open], _, onCleanup) => {
    if (!now?.hidesPasswords) return
    const report = () =>
      void runAsync('desktop_session_covered', { passwordsOpen: open })
    if (open) return report()
    const timer = setTimeout(report, 150)
    onCleanup(() => clearTimeout(timer))
  },
  { immediate: true },
)

async function runAsync(
  command: string,
  args?: Record<string, unknown>,
): Promise<void> {
  await invoke(command, args).catch((error: unknown) => {
    toast.error(t('desktop.bar.failed'), {
      id: command,
      description: errString(error),
    })
  })
}
</script>

<template>
  <div
    v-if="session"
    role="status"
    data-testid="desktop-session-bar"
    class="bg-card text-card-foreground border-destructive pointer-events-auto fixed top-2 left-1/2 z-[100] flex max-w-[calc(100%-1rem)] -translate-x-1/2 items-center gap-3 rounded-lg border-2 px-3 py-2 text-sm shadow-lg"
  >
    <span class="min-w-0 truncate">
      {{ session.paused ? t('desktop.bar.paused') : t('desktop.bar.running') }}
    </span>
    <UiButton
      v-if="session.paused"
      size="sm"
      variant="outline"
      @click="runAsync('desktop_session_continue')"
    >
      {{ t('desktop.bar.continue') }}
    </UiButton>
    <UiButton
      size="sm"
      variant="destructive"
      data-testid="desktop-session-stop"
      @click="runAsync('desktop_session_stop')"
    >
      {{ t('desktop.bar.stop') }}
    </UiButton>
  </div>
</template>
