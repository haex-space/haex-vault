/**
 * How the agent's look at the screen stands (spec 126 FR-010), one for the whole window: what Rust
 * says now and every change of it. `null` while no session runs.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'
import type { DesktopSessionView } from '~/types/bindings/DesktopSessionView'

const session = shallowRef<DesktopSessionView | null>(null)
let listening: Promise<void> | null = null

async function listenAsync() {
  let heard = false
  await listen<DesktopSessionView | null>(
    'desktop-session-changed',
    ({ payload }) => {
      heard = true
      session.value = payload
    },
  )
  const now = await invoke<DesktopSessionView | null>('desktop_session_state')
  // A change heard meanwhile is newer than this answer.
  if (!heard) session.value = now
}

export function useDesktopSession() {
  const { t } = useI18n()
  const { errString } = useErrorString()
  listening ??= listenAsync().catch((error: unknown) => {
    toast.error(t('desktop.bar.failed'), {
      id: 'desktop-session-state',
      description: errString(error),
    })
    listening = null
  })
  return { session }
}
