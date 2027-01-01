// Picking pages by a tag or a property (spec 133, US3): the label a place of the app names in its
// query, one at a time, so that picking one lists exactly the pages that carry it.
import type { TabLocation } from '../wm/navigation.ts'

export type WikiLabel =
  | { kind: 'tag'; tag: string }
  | { kind: 'property'; key: string; value: string }

/** The start page with the pages that carry `label`. */
export const labelLocation = (label: WikiLabel): TabLocation => ({
  path: '/',
  query:
    label.kind === 'tag'
      ? { tag: label.tag }
      : { key: label.key, value: label.value },
})

/** The label a query names, or `null`. */
export function labelOf(query: Record<string, string>): WikiLabel | null {
  if (query.tag) return { kind: 'tag', tag: query.tag }
  if (query.key)
    return { kind: 'property', key: query.key, value: query.value ?? '' }
  return null
}

/** The label as the text of a page writes it; a key may stand without a value. */
export const labelText = (label: WikiLabel): string =>
  label.kind === 'tag' ? `#${label.tag}` : `${label.key}: ${label.value || '–'}`
