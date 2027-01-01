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

/**
 * The one controller scheme as the person set it on this device (spec 131). It is in effect in
 * haex-vault's dialogs at once, and `useExtensionFrame` hands it to every extension.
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
    if (writing > 0) return
    const stored = await getPrefAsync(await scopeAsync(), KEY)
    if (writing > 0) return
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
    let failed = false
    try {
      await setPrefAsync(await scopeAsync(), KEY, JSON.stringify(next))
    } catch (error: unknown) {
      failed = true
      toast.error(t('settings.controller.saveFailed'), {
        description: errString(error),
      })
    } finally {
      writing -= 1
    }
    if (failed) await loadAsync().catch(() => {})
  }

  return { loadAsync, saveAsync }
}
