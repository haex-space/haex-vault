import { invoke } from '@tauri-apps/api/core'
import type { LocalNetwork } from '@bindings/LocalNetwork'

/** The question that is open right now; callers that come meanwhile wait for the same answer. */
let pending: { answered: Promise<void>; resolve: () => void } | null = null

/**
 * The permission to reach devices on the local network (spec 106, FR-021, FR-022). Android 17 asks
 * for one; everywhere else nothing is asked. `PermissionsLocalNetworkSheet` in `app.vue` shows the
 * question. The answer never stops anything: without the permission the devices meet through an
 * iroh-Relay.
 */
export function useLocalNetwork() {
  const open = useState<boolean>('local-network-sheet-open', () => false)

  /** What the system says now; never asks. */
  async function stateAsync(): Promise<LocalNetwork> {
    return await invoke<LocalNetwork>('local_network_permission')
  }

  /** Shows the system's own question. */
  async function requestAsync(): Promise<LocalNetwork> {
    return await invoke<LocalNetwork>('local_network_request')
  }

  /** Opens the app's page in the system's settings. */
  async function openSettingsAsync(): Promise<void> {
    await invoke('local_network_open_settings')
  }

  /**
   * Before something reaches another device: explains and asks while the system still would, and
   * comes back once the person answered. Never rejects, so what follows always runs.
   */
  async function ensureAskedAsync(): Promise<void> {
    if (pending) return await pending.answered
    try {
      if ((await stateAsync()) !== 'undecided') return
    } catch (error) {
      // The device is reached without the answer too; the log has the reason.
      console.error('[local-network] reading the permission failed', error)
      return
    }
    if (!pending) {
      let resolve!: () => void
      const answered = new Promise<void>((done) => (resolve = done))
      pending = { answered, resolve }
      open.value = true
    }
    await pending.answered
  }

  /** The person answered, either way: closes the sheet and lets the callers go on. */
  function finish(): void {
    open.value = false
    pending?.resolve()
    pending = null
  }

  return {
    open: readonly(open),
    stateAsync,
    requestAsync,
    openSettingsAsync,
    ensureAskedAsync,
    finish,
  }
}
