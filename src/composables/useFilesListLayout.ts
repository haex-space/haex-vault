import type { Entry } from '@bindings/Entry'
import type { FilesView } from '~/composables/useFilesPrefs'

const ROW_HEIGHT = 40
/** On a small screen (compact mode) a row is taller, so a finger hits it and its text is easy to read. */
const ROW_HEIGHT_COMPACT = 48
/** A row with the size and the date under the name: two lines and a larger icon. */
const ROW_HEIGHT_STACKED = 56
/**
 * Below this width of the list itself (not of the window: with two panels each has half) the size
 * and the date do not fit beside the name, so they go under it.
 */
const STACKED_BELOW = 576
const TILE_WIDTH = 132
const TILE_HEIGHT = 156

/**
 * The layout and the virtual rows of the folder view (spec 044 FR-008): how tall a row is (compact
 * mode, a list too narrow for its columns), how many tiles a grid row holds, and one virtual list
 * per view. Takes the list's container element, the view and the entries.
 */
export function useFilesListLayout(options: {
  container: Readonly<Ref<HTMLElement | null | undefined>>
  view: () => FilesView
  entries: () => Entry[]
}) {
  const wm = useWindowManagerStore()

  const { width } = useElementSize(options.container)
  const stacked = computed(
    () =>
      options.view() === 'list' &&
      width.value > 0 &&
      width.value < STACKED_BELOW,
  )
  const rowHeight = computed(() =>
    stacked.value
      ? ROW_HEIGHT_STACKED
      : wm.compact
        ? ROW_HEIGHT_COMPACT
        : ROW_HEIGHT,
  )
  const columns = computed(() =>
    Math.max(1, Math.floor((width.value || TILE_WIDTH) / TILE_WIDTH)),
  )

  /** The list's rows: one entry each. */
  const listRows = computed<Entry[][]>(() =>
    options.entries().map((entry) => [entry]),
  )
  /** The grid's rows: `columns` entries each. */
  const gridRows = computed<Entry[][]>(() => {
    const entries = options.entries()
    const out: Entry[][] = []
    for (let i = 0; i < entries.length; i += columns.value) {
      out.push(entries.slice(i, i + columns.value))
    }
    return out
  })

  // One virtual list per view, each with a fixed row height: given a function, VueUse adds up the
  // heights of all rows above the first one shown on every scroll, and the garbage of that stalled
  // a folder of 50 000 entries for more than half a second at a time (FR-008).
  const listVirtual = useVirtualList(listRows, {
    itemHeight: ROW_HEIGHT,
    overscan: 8,
  })
  const listVirtualCompact = useVirtualList(listRows, {
    itemHeight: ROW_HEIGHT_COMPACT,
    overscan: 8,
  })
  const listVirtualStacked = useVirtualList(listRows, {
    itemHeight: ROW_HEIGHT_STACKED,
    overscan: 8,
  })
  const gridVirtual = useVirtualList(gridRows, {
    itemHeight: TILE_HEIGHT,
    overscan: 8,
  })
  const virtual = computed(() =>
    options.view() !== 'list'
      ? gridVirtual
      : stacked.value
        ? listVirtualStacked
        : wm.compact
          ? listVirtualCompact
          : listVirtual,
  )
  const list = computed(() => virtual.value.list.value)
  const containerProps = computed(() => virtual.value.containerProps)
  const wrapperProps = computed(() => virtual.value.wrapperProps.value)

  /** Every virtual list back to its first row. */
  function scrollToTop() {
    listVirtual.scrollTo(0)
    listVirtualCompact.scrollTo(0)
    listVirtualStacked.scrollTo(0)
    gridVirtual.scrollTo(0)
  }

  return {
    TILE_WIDTH,
    TILE_HEIGHT,
    stacked,
    rowHeight,
    columns,
    list,
    containerProps,
    wrapperProps,
    scrollToTop,
  }
}
