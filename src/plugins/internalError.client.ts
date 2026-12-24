import { listen } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'

/** `locks::EVENT_FAILED` (src-tauri/src/locks.rs). */
const EVENT_FAILED = 'haex:internal-error'
/** One toast however many calls failed (ADR 0033). */
export const INTERNAL_ERROR_TOAST_ID = 'internal-error-restart'

/**
 * ADR 0033: a lock that guards vault state was poisoned, so the call that needed it failed and
 * every later one will too. The toast asks for a restart; it keeps its id, so repeated failures
 * update the one toast instead of stacking new ones.
 */
export default defineNuxtPlugin((nuxtApp) => {
  const i18n = nuxtApp.$i18n as { t: (key: string) => string }
  listen(EVENT_FAILED, () => {
    toast.error(i18n.t('errors.lockPoisoned'), { id: INTERNAL_ERROR_TOAST_ID })
  }).catch(() => {
    // No IPC (a plain browser): no backend that could fail.
  })
})
