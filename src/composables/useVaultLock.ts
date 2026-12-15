/**
 * Locks the vault (spec 013, FR-002): hands the latest window manager layout to the close command
 * so it can start closing immediately and drain the tracked save in the background.
 */
export function useVaultLock() {
  const wm = useWindowManagerStore()
  const { closeAsync } = useInstance()

  async function lock() {
    await closeAsync(wm.snapshotForClose()).catch(() => {})
  }

  return { lock }
}
