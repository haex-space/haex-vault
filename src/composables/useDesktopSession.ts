/**
 * How the agent's look at the screen stands (spec 126 FR-010), one for the whole window: what Rust
 * says now and every change of it. `null` while no session runs.
 */
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { DesktopSessionView } from '~/types/bindings/DesktopSessionView'

const session = shallowRef<DesktopSessionView | null>(null)
let listening: Promise<void> | null = null

async function listenAsync() {
  await listen<DesktopSessionView | null>(
    'desktop-session-changed',
    ({ payload }) => (session.value = payload),
  )
  session.value = await invoke<DesktopSessionView | null>(
    'desktop_session_state',
  )
}

export function useDesktopSession() {
  listening ??= listenAsync().catch((error: unknown) => {
    console.warn('desktop session state failed', error)
    listening = null
  })
  return { session }
}
