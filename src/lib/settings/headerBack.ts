// Where the header arrow of a settings view leads (spec 023 FR-009). Pure.
import { normalizePath, type TabHistory } from '../wm/navigation.ts'
import { categoryOf, locationFor, parentPathOf } from './registry.ts'

export type HeaderBack =
  { kind: 'back'; path: string } | { kind: 'push'; path: string }

/** FR-009: where the header arrow of the current location leads. Back to the previous station
 * when it lies in the same category (so KI → Lokale Modelle → Suche
 * returns to Lokale Modelle, and the search keeps its query), as a tab back without a
 * second entry; otherwise — after a deep link, a sidebar or search jump from another category —
 * to the registry parent. `undefined` for a category start page, which has no arrow. */
export function headerBack(history: TabHistory): HeaderBack | undefined {
  const current = history.entries[history.index]
  const here = current ? locationFor(current.location.path) : undefined
  const parentPath = here ? parentPathOf(here.location) : undefined
  if (!here || !parentPath) return undefined
  const previous = history.entries[history.index - 1]
  if (
    previous &&
    categoryOf(previous.location.path) === here.location.category
  ) {
    return { kind: 'back', path: normalizePath(previous.location.path) }
  }
  return { kind: 'push', path: normalizePath(parentPath) }
}
