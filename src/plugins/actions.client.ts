import { onBackButtonPress } from '@tauri-apps/api/app'
import { registerAgentMemoryActionHandlers } from '~/stores/agentMemoryActionHandlers'
import { registerAssistantActionHandlers } from '~/stores/assistantActionHandlers'
import { registerChatActionHandlers } from '~/stores/chatActionHandlers'
import { registerContactsActionHandlers } from '~/stores/contactsActionHandlers'
import { registerFileShareActionHandlers } from '~/stores/fileShareActionHandlers'
import { registerFilesActionHandlers } from '~/stores/filesActionHandlers'
import { registerLocalDataActionHandlers } from '~/stores/localDataActionHandlers'
import { registerSettingsActionHandlers } from '~/stores/settingsActionHandlers'
import type { Translate } from '~/composables/useModelInventory'
import { registerWmActionHandlers } from '~/stores/wmActionHandlers'
import { registerWmLayoutHandlers } from '~/stores/wmLayoutHandlers'

/**
 * Registers the global action handlers once at startup (spec
 * 020-tab-navigation, research R19). Tab-bound handlers register themselves
 * from their mounted app via `useWmTab().registerActionHandler`.
 *
 * Where the system has a back gesture (Android, spec 043 FR-013), it triggers
 * `wm.system.back` (research R7) instead of the webview's own history, which
 * haex-vault never uses as navigation state (FR-035). The device's capability table
 * decides, not the user agent.
 */
export default defineNuxtPlugin((nuxtApp) => {
  const wm = useWindowManagerStore()
  const scanSession = useScanSession()
  const t = ((key, params) => nuxtApp.$i18n.t(key, params ?? {})) as Translate
  registerWmActionHandlers(wm, t)
  registerWmLayoutHandlers(wm, t)
  registerChatActionHandlers(wm)
  registerContactsActionHandlers(wm)
  registerSettingsActionHandlers(wm)
  registerFilesActionHandlers(wm)
  registerFileShareActionHandlers(wm)
  registerAgentMemoryActionHandlers(wm)
  registerLocalDataActionHandlers(wm)
  registerAssistantActionHandlers(
    wm,
    () => String(nuxtApp.$i18n.locale.value),
    t,
  )

  // The decision logic behind `wm.system.back` is covered by `pnpm check:wm-navigation`, the
  // gesture itself by the e2e scenario `android-back-gesture`.
  const { readyAsync } = useDeviceCapabilities()
  void (async () => {
    // A failed read of the table is asked again for a few seconds: without it the handler would
    // never be registered, and the system's own back would send the app to the background.
    let table = await readyAsync()
    for (let attempt = 0; table === null && attempt < 20; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, 250))
      table = await readyAsync()
    }
    if (!table?.backGesture) return
    await onBackButtonPress(() => {
      // A running camera scan covers the page: back ends it first, nothing else moves.
      if (scanSession.active.value) {
        void scanSession.cancelAsync().catch((error: unknown) => {
          console.error('[scan] cancel failed', error)
        })
        return
      }
      // The e2e scenario counts the presses that reach the page, to tell a key the system lost from
      // one the window manager handled differently.
      const marks = document.documentElement.dataset
      marks.backPresses = String(Number(marks.backPresses ?? 0) + 1)
      void wm.runAction('wm.system.back')
    })
    // The e2e scenario presses the key only once it sees this mark.
    document.documentElement.dataset.backGesture = 'ready'
  })().catch((error: unknown) => {
    console.error('[wm] onBackButtonPress unavailable', error)
  })
})
