import { useEventListener } from '@vueuse/core'

/**
 * A paused link (spec 106, user story 3) tries to go on by itself every few seconds, but a phone
 * that comes back from standby has just got its network back: the first try should not wait out
 * the rest of a pause. Whenever the page becomes visible again, or the window gets focus, while
 * `active` says the link is paused, this asks it to try now. In any other state the command does
 * nothing, so a late call is harmless.
 */
export function useLinkResumeOnReturn(active: () => boolean) {
  const { joinResumeNowAsync } = useDeviceLink()

  function onReturn() {
    if (!active()) return
    // A try that cannot be asked for is not an error the person can act on; the retry timer goes on.
    joinResumeNowAsync().catch(() => {})
  }

  useEventListener(document, 'visibilitychange', () => {
    if (document.visibilityState === 'visible') onReturn()
  })
  useEventListener(window, 'focus', onReturn)
}
