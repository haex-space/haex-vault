import { listen } from '@tauri-apps/api/event'
import { toast } from 'vue-sonner'

const EVENT_PANIC = 'haex:backend-panic'

/**
 * A panic in the backend (issue #1336, RULE-8) shows one error toast. If the attached diagnostic
 * writer stored its location, the toast points to Messages; panic payloads are never logged. The
 * fixed id keeps several panics in a row to one toast.
 */
export default defineNuxtPlugin((nuxtApp) => {
  const i18n = nuxtApp.$i18n as { t: (key: string) => string }
  void listen<boolean>(EVENT_PANIC, ({ payload: recorded }) => {
    toast.error(
      i18n.t(recorded ? 'errors.backendPanic' : 'errors.backendPanicNoDetails'),
      { id: 'backend-panic' },
    )
  }).catch(() => {})
})
