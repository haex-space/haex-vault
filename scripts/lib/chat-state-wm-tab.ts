import type { PageGlobals } from './chat-state-harness.ts'

/** The chat page's `useWmTab()` double: records attention and the tab-bound action handlers into
 * the case's `pageGlobals`, everything else does nothing. */
export function wmTabDouble(pageGlobals: PageGlobals) {
  return {
    tabId: '',
    windowId: '',
    requestAttention: () => pageGlobals.attention?.push('request'),
    clearAttention: () => pageGlobals.attention?.push('clear'),
    setTitle: () => {},
    registerCloseGuard: () => () => {},
    closeSelf: () => {},
    appId: 'system.chat',
    openApp: () => {},
    registerActionHandler: (
      id: string,
      handler: (context: { input: Record<string, unknown> }) => unknown,
    ) => {
      pageGlobals.actionHandlers?.set(id, handler)
      return () => pageGlobals.actionHandlers?.delete(id)
    },
  }
}
