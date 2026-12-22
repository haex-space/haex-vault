// Native frame sessions by extension and tab. Restored layout tabs do not have sessions until
// mounted, so close decisions must count these registrations instead of all saved tabs.
const sessions = new Map<string, Set<string>>()

export const frameSessions = {
  opened(extensionId: string, tabId: string): void {
    const tabs = sessions.get(extensionId) ?? new Set<string>()
    tabs.add(tabId)
    sessions.set(extensionId, tabs)
  },
  closed(extensionId: string, tabId: string): void {
    const tabs = sessions.get(extensionId)
    if (!tabs) return
    tabs.delete(tabId)
    if (tabs.size === 0) sessions.delete(extensionId)
  },
  hasOutsideClose(extensionId: string, closing: ReadonlySet<string>): boolean {
    return [...(sessions.get(extensionId) ?? [])].some(
      (tabId) => !closing.has(tabId),
    )
  },
}
