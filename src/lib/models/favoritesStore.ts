// The favorites list of the model picker as a state machine (spec 120 FR-015 to FR-019, research R3).
// Pure: the composable supplies read, write and the error report, so the failure paths are checked by
// `scripts/check-chat-model-picker.ts` without Vue or Tauri.

export type FavoritesStoreDeps = {
  /** The stored list; rejects when the preference cannot be read. */
  read: () => Promise<string[]>
  /** Replaces the whole stored list; rejects when it cannot be written. */
  write: (list: readonly string[]) => Promise<void>
  /** The in-memory list changed (a toggle, a rollback, a load). */
  onChange: (list: readonly string[]) => void
  /** A read or write failed and the person must be told. */
  onError: () => void
}

export function createFavoritesStore(deps: FavoritesStoreDeps) {
  /** The list the picker shows: the stored one plus the toggles whose write is still pending. */
  let list: readonly string[] = []
  /** The last list known to be stored (read or written successfully). */
  let committed: readonly string[] = []
  let state: 'idle' | 'loading' | 'loaded' | 'failed' = 'idle'
  let pending: { modelId: string }[] = []
  let loadToken = 0
  /** Invalidates reads that overlap accepted changes or completed writes. */
  let mutationVersion = 0
  let queue: Promise<void> = Promise.resolve()

  function applyToggle(base: readonly string[], id: string): readonly string[] {
    return base.includes(id)
      ? base.filter((item) => item !== id)
      : [...base, id]
  }

  function optimisticList(): readonly string[] {
    return pending.reduce(
      (items, operation) => applyToggle(items, operation.modelId),
      committed,
    )
  }

  function setList(next: readonly string[]) {
    list = next
    deps.onChange(list)
  }

  async function load(): Promise<void> {
    const token = ++loadToken
    const version = mutationVersion
    // One report per outage: a read that fails again while already failed stays quiet.
    const alreadyReported = state === 'failed'
    state = 'loading'
    try {
      const stored = await deps.read()
      if (token !== loadToken) {
        return
      }
      if (version !== mutationVersion || pending.length > 0) {
        // A toggle or write made the cached state newer than this read. It remains safe to write:
        // the committed list and pending operations still define the complete local state.
        state = 'loaded'
        return
      }
      committed = stored
      state = 'loaded'
      // A toggle still being written owns the list until it settles.
      setList(committed)
    } catch {
      if (token !== loadToken) return
      if (state !== 'loaded') state = 'failed'
      if (!alreadyReported) deps.onError()
    }
  }

  /**
   * Stars or unstars `id` and writes the whole list. Refused (`false`) until a read has succeeded: the
   * in-memory list would be empty or partial and the write would replace the stored list (FR-018).
   * Resolves `true` once the write is stored, `false` if it was refused or failed.
   */
  function toggle(id: string): Promise<boolean> {
    // A failed read was reported when it failed; the stars are locked meanwhile, so this is a guard.
    if (state !== 'loaded') return Promise.resolve(false)
    const operation = { modelId: id }
    pending = [...pending, operation]
    mutationVersion++
    setList(optimisticList())
    const result = queue.then(async () => {
      const next = applyToggle(committed, id)
      try {
        await deps.write(next)
        committed = next
        state = 'loaded'
        return true
      } catch {
        deps.onError()
        return false
      } finally {
        pending = pending.filter((item) => item !== operation)
        mutationVersion++
        // Replay the remaining intents over the last list that was actually stored.
        setList(optimisticList())
      }
    })
    queue = result.then(() => {})
    return result
  }

  return {
    load,
    toggle,
    get list(): readonly string[] {
      return list
    },
    get loaded(): boolean {
      return state === 'loaded'
    },
  }
}
