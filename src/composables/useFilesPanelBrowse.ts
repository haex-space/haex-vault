import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import type { FilesPanelContext } from '~/composables/useFilesSplit'
import {
  admits,
  type FilesFilter,
  formatFilter,
  isFiltering,
  parseFilter,
} from '~/lib/files/filters'
import { type Sort, parentPath, visibleEntries } from '~/lib/files/state'

/**
 * What one file browser panel lists and how it moves between folders (spec 044 US4): the search
 * and the filter, both of which live in the tab's location, the entries that show (sorted, hidden
 * ones left out, filtered), and opening a folder, a search hit or the parent folder.
 */
export function useFilesPanelBrowse(options: {
  context: FilesPanelContext
  source: Readonly<Ref<SourceRef>>
  path: Readonly<Ref<string | null>>
  /** The entries of the open folder, as listed. */
  entries: Readonly<Ref<Entry[]>>
  sort: Readonly<Ref<Sort>>
}) {
  const { context, source, path } = options
  const place = context.place
  const prefs = useFilesPrefs()

  const searchQuery = computed(() => place.value.q ?? '')
  const filter = computed(() =>
    parseFilter({ t: place.value.t, s: place.value.s, d: place.value.d }),
  )
  const search = useFilesSearch(
    source,
    path,
    searchQuery,
    filter,
    prefs.showHidden,
  )

  function onSearch(query: string) {
    context.setQuery({ q: query.trim() || null })
  }

  function onFilter(next: FilesFilter) {
    context.setQuery(formatFilter(next))
  }

  const shown = computed(() => {
    const visible = visibleEntries(
      options.entries.value,
      options.sort.value,
      prefs.showHidden.value,
    )
    if (!isFiltering(filter.value)) return visible
    const now = Date.now()
    return visible.filter((entry) => admits(entry, filter.value, now))
  })

  /** Opens a folder, with the filter kept and the search ended. */
  function go(target: string, open?: string) {
    const { t: types, s: size, d: date, vw, so } = place.value
    context.go({
      source: source.value,
      path: target,
      open,
      t: types,
      s: size,
      d: date,
      vw,
      so,
    })
  }

  /** A search hit: a folder opens, a file opens in its folder's viewer. */
  function openHit(entry: Entry) {
    if (entry.kind === 'dir') {
      go(entry.path)
      return
    }
    const parent = parentPath(entry.path)
    if (parent) go(parent, entry.name)
  }

  function goUp() {
    const parent = path.value ? parentPath(path.value) : null
    if (parent) go(parent)
  }

  return {
    searchQuery,
    filter,
    search,
    onSearch,
    onFilter,
    shown,
    go,
    openHit,
    goUp,
  }
}
