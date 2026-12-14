import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

import { runMediaProbe } from '~/lib/platformProbeMedia'
import type { WindowRequest } from '~/types/bindings/WindowRequest'
import type { WindowStep } from '~/types/bindings/WindowStep'

/**
 * The checks only the window can run (spec 111 R6): the backend asks by `selftest://window-checks`,
 * the window plays, seeks and draws the media files it names and gives the steps back through
 * `selftest_window_steps`. The steps are those of the CI's platform probe, so there is one
 * implementation of each.
 */
export default defineNuxtPlugin(() => {
  void listen<WindowRequest>('selftest://window-checks', async (event) => {
    const { runId, checks, media } = event.payload
    let steps: WindowStep[]
    try {
      steps = (await runMediaProbe(media))
        .filter((step) => checks.includes(step.name))
        .map((step) => ({
          name: step.name,
          ok: step.ok,
          detail: step.detail ?? null,
        }))
    } catch (error) {
      // A check that throws is a failed step; the backend then reports the missing ones.
      steps = [{ name: 'window', ok: false, detail: String(error) }]
    }
    await invoke('selftest_window_steps', { runId, steps }).catch((error) => {
      console.error('self-test window steps could not be reported', error)
    })
  })
})
