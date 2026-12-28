import { useEventListener } from '@vueuse/core'

/**
 * Runs when the person comes back to HaexVault: the page becomes visible again or the window gets
 * the focus. For what may have changed meanwhile, such as a permission given in the system's
 * settings, which Android does not report. Both events can follow one return, so what runs here
 * must bear being run twice.
 */
export function useAppReturn(onReturn: () => void) {
  function onEvent() {
    if (document.visibilityState === 'visible') onReturn()
  }
  useEventListener(document, 'visibilitychange', onEvent)
  useEventListener(window, 'focus', onEvent)
}
