import type { Entry } from '@bindings/Entry'
import {
  bandBetween,
  bandSelection,
  type CellGrid,
  indexesInBand,
  type Selection,
} from '~/lib/files/clipboard'

/** How far the pointer moves before a press becomes a band, so a click stays a click. */
const BAND_THRESHOLD = 4
/** The zone along the top and bottom edge that scrolls while a band is dragged. */
const BAND_EDGE = 32

/**
 * Selecting with a band in the folder view (spec 044): a press with the mouse on the empty area,
 * then a drag of a few pixels, pulls up a band over the entries. The rows are virtual, so the band
 * is worked out from the layout (`indexesInBand`) and not from the elements on screen; dragging past
 * the top or bottom edge scrolls. Takes the scrolling list element, the layout of its cells, what is
 * selected and the entries; reports the selection the band makes through `band`.
 */
export function useFilesBand(options: {
  scroller: () => HTMLElement | null | undefined
  cells: () => CellGrid
  entries: () => Entry[]
  selected: () => readonly string[]
  selectionAnchor: () => string | null
  band: (selection: Selection) => void
  clear: () => void
}) {
  /** The drawn band, in the list's visible pixels. */
  const bandBox = ref<{
    left: number
    top: number
    width: number
    height: number
  } | null>(null)

  let bandPress: { x: number; y: number } | null = null
  let bandPointer: { x: number; y: number } | null = null
  let bandBase: Selection = { paths: [], anchor: null }
  let bandAdditive = false
  let bandActive = false
  let bandFrame = 0
  let bandHits: string[] | null = null
  /** The click that ends a band must not clear what the band selected. */
  let swallowClick = false

  function onBandDown(event: PointerEvent) {
    if (event.pointerType !== 'mouse' || event.button !== 0) return
    const scroller = options.scroller()
    if (!scroller) return
    if ((event.target as HTMLElement | null)?.closest('[data-path]')) return
    const rect = scroller.getBoundingClientRect()
    // The scroll bar is no empty area.
    if (event.clientX - rect.left >= scroller.clientWidth) return
    bandPress = {
      x: event.clientX - rect.left + scroller.scrollLeft,
      y: event.clientY - rect.top + scroller.scrollTop,
    }
    bandPointer = { x: event.clientX, y: event.clientY }
    bandAdditive = event.ctrlKey || event.metaKey || event.shiftKey
    bandBase = {
      paths: [...options.selected()],
      anchor: options.selectionAnchor(),
    }
    bandHits = null
    scroller.setPointerCapture(event.pointerId)
  }

  function onBandMove(event: PointerEvent) {
    if (!bandPress) return
    bandPointer = { x: event.clientX, y: event.clientY }
    updateBand()
  }

  function updateBand() {
    const scroller = options.scroller()
    if (!scroller || !bandPress || !bandPointer) return
    const rect = scroller.getBoundingClientRect()
    const to = {
      x:
        Math.min(Math.max(bandPointer.x - rect.left, 0), scroller.clientWidth) +
        scroller.scrollLeft,
      y: bandPointer.y - rect.top + scroller.scrollTop,
    }
    if (!bandActive) {
      if (Math.hypot(to.x - bandPress.x, to.y - bandPress.y) < BAND_THRESHOLD)
        return
      bandActive = true
      bandFrame = requestAnimationFrame(bandTick)
    }
    const box = bandBetween(bandPress, to)
    bandBox.value = {
      left: box.left - scroller.scrollLeft,
      top: box.top - scroller.scrollTop,
      width: box.right - box.left,
      height: box.bottom - box.top,
    }
    const entries = options.entries()
    const hits = indexesInBand(box, options.cells(), entries.length).map(
      (index) => entries[index]!.path,
    )
    if (
      bandHits !== null &&
      hits.length === bandHits.length &&
      hits.every((path, index) => path === bandHits![index])
    )
      return
    bandHits = hits
    options.band(bandSelection(bandBase, hits, bandAdditive))
  }

  /** Scrolls while the pointer is held near the top or bottom edge, and follows the wheel. */
  function bandTick() {
    bandFrame = 0
    const scroller = options.scroller()
    if (!bandActive || !scroller || !bandPointer) return
    const rect = scroller.getBoundingClientRect()
    const above = rect.top + BAND_EDGE - bandPointer.y
    const below = bandPointer.y - (rect.bottom - BAND_EDGE)
    if (above > 0) scroller.scrollTop -= Math.min(above, BAND_EDGE * 2) / 3
    else if (below > 0) scroller.scrollTop += Math.min(below, BAND_EDGE * 2) / 3
    updateBand()
    bandFrame = requestAnimationFrame(bandTick)
  }

  function onBandEnd(event: PointerEvent) {
    if (!bandPress) return
    const scroller = options.scroller()
    if (scroller?.hasPointerCapture(event.pointerId))
      scroller.releasePointerCapture(event.pointerId)
    if (bandActive) {
      swallowClick = true
      setTimeout(() => (swallowClick = false), 0)
    }
    bandPress = null
    bandPointer = null
    bandActive = false
    bandBox.value = null
    if (bandFrame) cancelAnimationFrame(bandFrame)
    bandFrame = 0
  }

  onBeforeUnmount(() => {
    if (bandFrame) cancelAnimationFrame(bandFrame)
  })

  function onBackgroundClick(event: MouseEvent) {
    if (swallowClick) return
    if (!(event.target as HTMLElement | null)?.closest('[data-path]')) {
      options.clear()
    }
  }

  return { bandBox, onBandDown, onBandMove, onBandEnd, onBackgroundClick }
}
