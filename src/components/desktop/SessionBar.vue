<script setup lang="ts">
/**
 * Shows that an agent sees the screen and offers the stop (spec 126 FR-010, FR-011), over every
 * app of the window. After the user moved the pointer the agent sees nothing until "Continue".
 */
import { invoke } from '@tauri-apps/api/core'
import { toast } from 'vue-sonner'

const { t } = useI18n()
const { errString } = useErrorString()
const { session } = useDesktopSession()

// The agent gets no picture until the cover over the passwords is painted.
watch(
  session,
  async (now) => {
    if (!now?.hidesPasswords) return
    await nextTick()
    setTimeout(() => void runAsync('desktop_session_covered'), 150)
  },
  { immediate: true },
)

async function runAsync(command: string): Promise<void> {
  await invoke(command).catch((error: unknown) => {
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
