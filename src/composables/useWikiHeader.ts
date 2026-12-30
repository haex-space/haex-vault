import { wikiHeader, wikiHeaderCommand } from '~/lib/wiki/header'

/**
 * The first row of the wiki is its window's header. The search is bound to `?q=` of the start page;
 * typing on a page of the wiki goes there, so back returns to that page.
 */
export function useWikiHeader(
  sidebarVisible: () => boolean,
  toggleSidebar: () => void,
  addPage: () => void,
) {
  const { t } = useI18n()
  const router = useTabRouter()

  const query = ref(router.route.query.q ?? '')
  // A history step to another place or another search puts its own text into the field.
  watch(
    () => router.route.query.q ?? '',
    (value) => {
      if (value !== query.value) query.value = value
    },
  )

  function search(text: string) {
    query.value = text
    const q = text.trim() ? text : null
    if (router.route.path === '/') router.setQuery({ q })
    else if (q) router.push({ path: '/', query: { q } })
  }

  useWmHeader(
    () =>
      wikiHeader(
        { sidebarVisible: sidebarVisible(), query: query.value },
        (key) => t(key),
      ),
    (event) => {
      const command = wikiHeaderCommand(event)
      if (command?.kind === 'sidebar') toggleSidebar()
      if (command?.kind === 'search') search(command.text)
      if (command?.kind === 'add') addPage()
    },
  )
}
