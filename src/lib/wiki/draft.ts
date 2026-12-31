// The unsaved text of a wiki page (spec 133, US2): what it started from, and how it is saved so that
// a change made meanwhile is never overwritten. Pure.
import type { WikiHead } from './types.ts'

export interface WikiDraft {
  text: string
  /** The text it started from. */
  base: string
  reason: string
  /** The versions it started from: none for a page without text, several to end a conflict. */
  parents: string[]
}

/** A draft from what the page says now; in a conflict it starts with the newest version. */
export function startDraft(heads: readonly WikiHead[]): WikiDraft {
  const text = heads[0]?.own_text ?? ''
  return { text, base: text, reason: '', parents: heads.map(({ id }) => id) }
}

/** The draft once the page changed: a changed text stays, an unchanged one is that of the page now. */
export function refreshDraft(
  draft: WikiDraft,
  heads: readonly WikiHead[],
): WikiDraft {
  return isDirty(draft) ? draft : { ...startDraft(heads), reason: draft.reason }
}

export const isDirty = (draft: WikiDraft): boolean => draft.text !== draft.base

/** Whether the page changed since the draft was started. */
export function isOutdated(
  draft: WikiDraft,
  heads: readonly WikiHead[],
): boolean {
  return (
    draft.parents.length !== heads.length ||
    heads.some(({ id }) => !draft.parents.includes(id))
  )
}

export type WikiSave =
  | { kind: 'save'; parent: string | null }
  /** Ends the conflict between exactly these versions. */
  | { kind: 'merge'; heads: string[] }

/**
 * How the draft is saved. It follows the version it started from, so a version that came meanwhile
 * stands beside it as a conflict. Only a draft that was started in a conflict ends one, and only
 * between the versions the user was shown. A draft for a page that had no text follows the text it
 * got since, which the editor shows below the field: a page has one first version.
 */
export function saveOf(draft: WikiDraft, heads: readonly WikiHead[]): WikiSave {
  if (draft.parents.length > 1 && !isOutdated(draft, heads)) {
    return { kind: 'merge', heads: draft.parents }
  }
  if (draft.parents.length === 0 && heads.length > 1) {
    return { kind: 'merge', heads: heads.map(({ id }) => id) }
  }
  return { kind: 'save', parent: draft.parents[0] ?? heads[0]?.id ?? null }
}

/** The versions to show beside the draft: all but the one its text started from. */
export function otherVersions(
  draft: WikiDraft,
  heads: readonly WikiHead[],
): WikiHead[] {
  return heads.filter(({ id }) => id !== draft.parents[0])
}

/** `text` with `added` at the cursor, and where the cursor goes. */
export function insertAt(
  text: string,
  added: string,
  start: number,
  end: number,
): { text: string; cursor: number } {
  return {
    text: text.slice(0, start) + added + text.slice(end),
    cursor: start + added.length,
  }
}
