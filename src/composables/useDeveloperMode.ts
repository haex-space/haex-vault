import { invoke } from '@tauri-apps/api/core'
import type { DevModeState } from '@bindings/DevModeState'

/**
 * Whether developer mode is on for this device (spec 017 US12, the setting `useExtensionHost` reads).
 * The developer category of the settings is shown only while it is on (spec 111). Switching it
 * reloads the window, so one read when the component appears is enough.
 */
export function useDeveloperMode() {
  const enabled = ref(false)
  onMounted(async () => {
    try {
      enabled.value = (
        await invoke<DevModeState>('extension_dev_mode_get')
      ).enabled
    } catch {
      // Without an answer the developer category stays hidden.
    }
  })
  return enabled
}
