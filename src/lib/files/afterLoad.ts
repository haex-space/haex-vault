/**
 * State that is read once and changed by the user (the preferences of the file browser). A change made
 * before the first read ended waits for it: applied at once it would be lost to the stored state, or
 * saved without it. When the read failed the change is refused, as saving would replace what is stored
 * and could not be read; the next change reads again.
 */
export function createAfterLoad(
  load: () => Promise<void>,
  onRefused: (error: unknown) => void,
) {
  let loading: Promise<void> | null = null
  let loaded = false
  let failure: unknown

  /** Reads once; later calls share the first read. A failed one is tried again by the next call. */
  function ensureLoaded(): Promise<void> {
    loading ??= load().then(
      () => {
        loaded = true
      },
      (error: unknown) => {
        failure = error
        loading = null
      },
    )
    return loading
  }

  /** Applies `apply` now, or once the state is read. */
  async function change(apply: () => void): Promise<void> {
    if (!loaded) await ensureLoaded()
    if (loaded) apply()
    else onRefused(failure)
  }

  return { ensureLoaded, change }
}
