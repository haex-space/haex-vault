// The knowledge-base settings of haex-brain in "KI → Wissensbasis" (haex-brain T069): what a typed
// number may be and how a permitted source is added. Rust checks the settings again. Pure —
// `scripts/check-knowledge-settings.ts` tests it.

/** The largest number the backend keeps (`u32`). */
const MAX_COUNT = 0xffffffff

/** A typed number of days or attempts: a whole number from 1, else `null`. */
export function parseCount(text: string): number | null {
  const trimmed = text.trim()
  if (!/^\d+$/.test(trimmed)) return null
  const count = Number(trimmed)
  return count >= 1 && count <= MAX_COUNT ? count : null
}

/** `sources` with `typed` added at the end; `null` when it is blank or already listed. */
export function addSource(
  sources: readonly string[],
  typed: string,
): string[] | null {
  const source = typed.trim()
  if (!source || sources.includes(source)) return null
  return [...sources, source]
}
