import type {
  CloseGuard,
  CloseGuardResult,
  WmState,
  WmTab,
} from '../lib/wm/types.ts'

/**
 * Close-guard queries of the window manager store (spec 015-workspace-shell, FR-014,
 * FR-021), moved out of `stores/windowManager.ts` unchanged to keep it below the
 * 500-line limit when spec 020 added navigation there. Each guard is told which tabs close
 * together (spec 110 FR-030).
 */
export function createWmGuards(
  state: WmState,
  guardOf: (tabId: string) => CloseGuard | null | undefined,
) {
  /** The non-null results of the guards of `tabs`, each told that `tabs` close. */
  function resultsOf(tabs: readonly WmTab[]): CloseGuardResult[] {
    const closing = new Set(tabs.map((tab) => tab.id))
    const results: CloseGuardResult[] = []
    for (const tab of tabs) {
      const result = guardOf(tab.id)?.({ closing })
      if (result) results.push(result)
    }
    return results
  }

  /** Every non-null close-guard result across the window's tabs (FR-014, for closing the whole
   * window) — a tab without a registered guard, or whose guard currently allows closing,
   * contributes nothing. */
  function guardResultsFor(windowId: string): CloseGuardResult[] {
    const window = state.windows.find((w) => w.id === windowId)
    return window ? resultsOf(window.tabs) : []
  }

  /** One tab's own close-guard result (FR-014, for closing just that tab) — `null` if it has none
   * registered or its guard currently allows closing. */
  function guardResultForTab(tabId: string): CloseGuardResult | null {
    return guardOf(tabId)?.({ closing: new Set([tabId]) }) ?? null
  }

  /** Every non-null close-guard result across every window in the workspace (FR-021, for deleting
   * it) — `guardResultsFor` extended to the whole workspace, all its tabs closing together. */
  function guardResultsForWorkspace(workspaceId: string): CloseGuardResult[] {
    return resultsOf(
      state.windows
        .filter((window) => window.workspaceId === workspaceId)
        .flatMap((window) => window.tabs),
    )
  }

  return { guardResultsFor, guardResultForTab, guardResultsForWorkspace }
}
