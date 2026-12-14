import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { effectScope, watch } from 'vue'
import { useVueSonner, type ToastT } from 'vue-sonner'

import {
  createRecorder,
  MESSAGE_HISTORY_CLEARED_EVENT,
  type KeptToast,
} from '~/lib/messageHistory'
import { useExtensionsStore } from '~/stores/extensions'
import { useWindowManagerStore } from '~/stores/windowManager'

const EVENT_SESSION = 'haex:message-history-session'

/**
 * Keeps every toast shown while a vault is unlocked (spec 117 US1): the toast library's list is
 * watched into the pure recorder, which sends each new or changed toast with the vault session's
 * token. The token comes from the message history's own session (research R3), not from the
 * diagnostic log, which has none when its folder cannot be written.
 *
 * Sending is best effort: a failure is dropped and never logged nor shown, since a toast about it
 * would be kept and fail again.
 */
export default defineNuxtPlugin((nuxtApp) => {
  const i18n = nuxtApp.$i18n as { t: (key: string, params?: object) => string }

  /** The title of the active tab of the focused window, as the tab bar shows it. */
  const focusedOrigin = (): string => {
    try {
      const wm = useWindowManagerStore()
      const window = wm.windows.find((w) => w.id === wm.activeWindowId)
      const info = window ? wm.windowDisplayInfo(window) : null
      if (!info) return ''
      return (
        info.titleOverride ??
        (info.titleKey ? i18n.t(info.titleKey, info.titleParams) : '')
      )
    } catch {
      return ''
    }
  }

  // An older write must finish before the same toast's newer content is sent.
  const pendingById = new Map<string, Promise<void>>()
  const recorder = createRecorder({
    now: () => Date.now(),
    newId: () => crypto.randomUUID(),
    origin: focusedOrigin,
    extensionName: (id) => {
      try {
        return (
          useExtensionsStore().list.find((e) => e.id === id)?.title || undefined
        )
      } catch {
        return undefined
      }
    },
    send: (sessionId: string, toast: KeptToast) => {
      const previous = pendingById.get(toast.id) ?? Promise.resolve()
      const current = previous
        .then(() => invoke('message_history_record', { sessionId, toast }))
        .then(() => undefined)
        .catch(() => {})
      pendingById.set(toast.id, current)
      void current.then(() => {
        if (pendingById.get(toast.id) === current) pendingById.delete(toast.id)
      })
    },
  })

  // Its own scope: the plugin lives as long as the page, not as long as a component.
  effectScope(true).run(() => {
    window.addEventListener(MESSAGE_HISTORY_CLEARED_EVENT, recorder.reset)
    const { activeToasts } = useVueSonner()
    let shown = new Map<string | number, ToastT>()
    watch(activeToasts, (toasts) => {
      const next = new Map<string | number, ToastT>()
      for (const toast of toasts) {
        next.set(toast.id, toast)
        if (shown.get(toast.id) !== toast) {
          try {
            recorder.seen(toast)
          } catch {
            // Keeping a toast must never break showing it.
          }
        }
      }
      for (const id of shown.keys()) if (!next.has(id)) recorder.dismissed(id)
      shown = next
    })
  })

  // Listen first, then read: an unlock between the two cannot be missed, and its event wins.
  let eventSeen = false
  void listen<string | null>(EVENT_SESSION, (event) => {
    eventSeen = true
    recorder.setSession(event.payload)
  })
    .then(() => invoke<string | null>('message_history_session'))
    .then((token) => {
      if (!eventSeen) recorder.setSession(token)
    })
    .catch(() => {})
})
