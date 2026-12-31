// The places of the app "Wiki" (spec 133) as route patterns with fixed title keys. Pure — the Vue
// side attaches the components in `components/wm/appRoutes.ts`. No title or text of a page goes into
// a path or a tab title (FR-009); a path carries the id of a page only.

export type WikiLocation = {
  id: 'home' | 'page'
  /** Route pattern relative to `/` (`''` is `/` itself). */
  pattern: string
  titleKey: string
}

export const WIKI_LOCATIONS: readonly WikiLocation[] = [
  { id: 'home', pattern: '', titleKey: 'wm.wiki.home' },
  { id: 'page', pattern: 'page/:id', titleKey: 'wm.wiki.page' },
]

export const pagePath = (id: string): string => `/page/${id}`
