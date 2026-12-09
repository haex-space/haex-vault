/**
 * The pure list logic of the page "Meldungen" (spec 117 `contracts/commands.md`, "Order of a page"):
 * the order of entries, the merge by `(source, key)` and the draining of new entries after a cursor.
 * No DOM global and no Tauri import, so a node test runs it.
 */

/** The fields of `MessageHistoryEntry` the list orders and merges by. */
export interface ListEntry {
  source: string
  key: string
  at: number
}

export interface Cursor {
  at: number
  source: string
  key: string
}

export interface ListPage<E extends ListEntry> {
  entries: E[]
  more: boolean
}

/** Every refresh asks from this long before the newest entry, for entries that came late (R7). */
export const OVERLAP_MS = 30_000
/** The backend keeps at most this many toast entries for the current device. */
export const MAX_RETAINED_ENTRIES = 500
/** Above this many new entries the page loads the newest again instead of merging. */
export const MAX_DRAIN = 1_000

/** The cursor of an entry. */
export function cursorOf(entry: ListEntry): Cursor {
  return { at: entry.at, source: entry.source, key: entry.key }
}

/** Orders like the backend: `(at, source, key)`, the greater first. */
export function compareNewestFirst(a: ListEntry, b: ListEntry): number {
  if (a.at !== b.at) return b.at - a.at
  if (a.source !== b.source) return a.source < b.source ? 1 : -1
  if (a.key !== b.key) return a.key < b.key ? 1 : -1
  return 0
}

const identity = (entry: ListEntry) => `${entry.source}\u0000${entry.key}`

/** `list` with `incoming` merged in: an entry of the same `(source, key)` is replaced (a toast that
 * changed), the rest is added; newest first. */
export function mergeEntries<E extends ListEntry>(
  list: readonly E[],
  incoming: readonly E[],
): E[] {
  const byId = new Map<string, E>()
  for (const entry of list) byId.set(identity(entry), entry)
  for (const entry of incoming) byId.set(identity(entry), entry)
  let retainedToasts = 0
  return [...byId.values()].sort(compareNewestFirst).filter((entry) => {
    if (entry.source !== 'toast') return true
    retainedToasts += 1
    return retainedToasts <= MAX_RETAINED_ENTRIES
  })
}

/** The cursor a refresh starts from: `OVERLAP_MS` before the newest entry, before every entry of
 * that time. */
export function refreshCursor(newest: ListEntry): Cursor {
  return { at: newest.at - OVERLAP_MS, source: '', key: '' }
}

/**
 * Reads the entries after `from` page by page until none remain. `null` when more than
 * `MAX_DRAIN` came: the page then loads the newest again.
 */
export async function drainNewer<E extends ListEntry>(
  read: (cursor: Cursor) => Promise<ListPage<E>>,
  from: Cursor,
): Promise<E[] | null> {
  const found: E[] = []
  let cursor = from
  for (;;) {
    const page = await read(cursor)
    found.push(...page.entries)
    if (found.length > MAX_DRAIN) return null
    const last = page.entries.at(-1)
    if (!page.more || !last) return found
    cursor = cursorOf(last)
  }
}
