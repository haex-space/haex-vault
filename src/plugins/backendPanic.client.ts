import { listen } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'

const EVENT_PANIC = 'haex:backend-panic'

/**
 * A panic in the backend (issue #1336, RULE-8) shows one error toast; its location and message are
 * in the diagnostic log, which the "Meldungen" page shows. The fixed id keeps several panics in a
 * row to one toast.
 */
export default defineNuxtPlugin((nuxtApp) => {
  const i18n = nuxtApp.$i18n as { t: (key: string) => string }
  void listen(EVENT_PANIC, () => {
    toast.error(i18n.t('errors.backendPanic'), { id: 'backend-panic' })
  }).catch(() => {})
})
