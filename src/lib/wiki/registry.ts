// The places of the app "Wiki" (spec 133) as route patterns with fixed title keys. Pure — the Vue
// side attaches the components in `components/wm/appRoutes.ts`. No title or text of a page goes into
// a path or a tab title (FR-009); a path carries the id of a page or a wiki only.

export type WikiLocation = {
  id: 'home' | 'page' | 'edit' | 'history' | 'graph' | 'trash'
  /** Route pattern relative to `/` (`''` is `/` itself). */
  pattern: string
  titleKey: string
}

export const WIKI_LOCATIONS: readonly WikiLocation[] = [
  { id: 'home', pattern: '', titleKey: 'wm.wiki.home' },
  { id: 'page', pattern: 'page/:id', titleKey: 'wm.wiki.page' },
  { id: 'edit', pattern: 'page/:id/edit', titleKey: 'wm.wiki.edit' },
  { id: 'history', pattern: 'page/:id/history', titleKey: 'wm.wiki.history' },
  { id: 'graph', pattern: 'graph/:id', titleKey: 'wm.wiki.graph' },
  { id: 'trash', pattern: 'trash', titleKey: 'wm.wiki.trash' },
]

export const pagePath = (id: string): string => `/page/${id}`
export const editPath = (id: string): string => `/page/${id}/edit`
export const historyPath = (id: string): string => `/page/${id}/history`
export const TRASH_PATH = '/trash'
/** The graph of a wiki; `page` narrows it to that page and those it is linked with. */
export const graphPath = (wiki: string, page?: string): string =>
  page ? `/graph/${wiki}?page=${page}` : `/graph/${wiki}`
