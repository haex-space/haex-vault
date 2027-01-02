import { shallowRef } from 'vue'
import { toast } from 'vue-sonner'
import {
  controllerScheme,
  parseControllerScheme,
  type ControllerScheme,
} from '#haex-ui/lib/controller/scheme'
import { usePreferences, type PrefScope } from '~/composables/usePreferences'

/** Device preference, never synced: which button a controller has where depends on the system. */
const KEY = 'controller.scheme'

let writing = 0
/** Counts the saves, so a read that began before one is not applied after it. */
let generation = 0
let writes: Promise<void> = Promise.resolve()
/** A change asked to be read while a save was under way: read once the saves are done. */
let missed = false
/** Counts the reads: only the answer of the latest one is applied. */
let reads = 0
/** The button in the settings that waits for a press of the controller, which is meant for it alone. */
export const controllerAskedBy = shallowRef<HTMLElement | null>(null)

/**
 * The one controller scheme as the person set it on this device (spec 131). It is in effect in
 * haex-vault's dialogs at once, and `useExtensionFrame` hands it to every extension. Saves run one
 * after another in the order they were asked for.
 */
export function useControllerSettings() {
  const { getPrefAsync, setPrefAsync } = usePreferences()
  const { currentDeviceInfoAsync } = useDevice()
  const { t } = useI18n()
  const { errString } = useErrorString()

  async function scopeAsync(): Promise<PrefScope> {
    const { vaultDeviceUuid } = await currentDeviceInfoAsync()
    return { kind: 'device', uuid: vaultDeviceUuid }
  }

  /** Also after a change in another window of this device. */
  async function loadAsync(): Promise<void> {
    if (writing > 0) {
      missed = true
      return
    }
    const before = generation
    const mine = ++reads
    const stored = await getPrefAsync(await scopeAsync(), KEY)
    if (mine !== reads) return
    // A save came in between: what was read may be from before it.
    if (before !== generation) return loadAsync()
    let value: unknown = null
    try {
      value = stored && JSON.parse(stored)
    } catch {
      // Not readable: the defaults.
    }
    const next = parseControllerScheme(value)
    if (JSON.stringify(next) !== JSON.stringify(controllerScheme.value))
      controllerScheme.value = next
  }

  async function saveAsync(next: ControllerScheme): Promise<void> {
    controllerScheme.value = next
    writing += 1
    generation += 1
    let failed = false
    try {
      const write = writes.then(async () =>
        setPrefAsync(await scopeAsync(), KEY, JSON.stringify(next)),
      )
      writes = write.catch(() => {})
      await write
    } catch (error: unknown) {
      failed = true
      toast.error(t('settings.controller.saveFailed'), {
        description: errString(error),
      })
    } finally {
      writing -= 1
    }
    if (failed) missed = true
    if (writing === 0 && missed) {
      missed = false
      await loadAsync().catch((error: unknown) => {
        toast.error(t('wm.preferencesLoadFailed'), {
          id: 'workspace-preferences-load-failed',
          description: errString(error),
        })
      })
    }
  }

  return { loadAsync, saveAsync }
}
