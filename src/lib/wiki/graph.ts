// The graph of a wiki (spec 133, US3): its pages as points and the links between them as lines, and
// where the points go. Pure, relative `.ts` imports only, so `scripts/check-wiki-graph.ts` loads it.
import {
  forceCollide,
  forceLink,
  forceManyBody,
  forceSimulation,
  forceX,
  forceY,
  type SimulationNodeDatum,
} from 'd3-force'
import type { WikiEdge, WikiPageRef } from './types.ts'

export interface GraphPoint {
  id: string
  title: string
  /** How many of the shown pages it is linked with, in either direction. */
  links: number
}

export interface WikiGraph {
  points: GraphPoint[]
  /** Two linked pages, once, whichever of them links to the other. */
  lines: { a: string; b: string }[]
}

/**
 * The pages and what links them; with `around`, that page with the pages it is directly linked
 * with. A link to a page that is not in `pages` is left out.
 */
export function wikiGraph(
  pages: readonly WikiPageRef[],
  edges: readonly WikiEdge[],
  around: string | null = null,
): WikiGraph {
  const known = new Set(pages.map(({ id }) => id))
  const lines = new Map<string, { a: string; b: string }>()
  for (const { from, to } of edges) {
    if (from === to || !known.has(from) || !known.has(to)) continue
    const [a, b] = from < to ? [from, to] : [to, from]
    lines.set(`${a} ${b}`, { a, b })
  }
  let shown = known
  if (around !== null) {
    shown = new Set(known.has(around) ? [around] : [])
    for (const { a, b } of lines.values()) {
      if (a === around) shown.add(b)
      if (b === around) shown.add(a)
    }
  }
  const kept = [...lines.values()].filter(
    ({ a, b }) => shown.has(a) && shown.has(b),
  )
  const links = new Map<string, number>()
  for (const { a, b } of kept) {
    links.set(a, (links.get(a) ?? 0) + 1)
    links.set(b, (links.get(b) ?? 0) + 1)
  }
  return {
    points: pages
      .filter(({ id }) => shown.has(id))
      .map(({ id, title }) => ({ id, title, links: links.get(id) ?? 0 })),
    lines: kept,
  }
}

/** A page many others are linked with is drawn larger. */
export const pointRadius = ({ links }: GraphPoint): number =>
  5 + Math.min(10, 2 * Math.sqrt(links))

export type Place = { x: number; y: number }

/**
 * Where the points go: linked ones near each other, none on another. The same graph always gets the
 * same places. Points that had one in `before` start from there, so a change moves little.
 */
export function placePoints(
  graph: WikiGraph,
  before: ReadonlyMap<string, Place> = new Map(),
): Map<string, Place> {
  type Node = GraphPoint & SimulationNodeDatum
  const nodes: Node[] = graph.points.map((point) => ({
    ...point,
    ...before.get(point.id),
  }))
  // The window stands still meanwhile, so a very large wiki gets a rougher picture.
  const ticks = Math.min(300, Math.ceil(300_000 / Math.max(1, nodes.length)))
  forceSimulation(nodes)
    .force(
      'link',
      forceLink<Node, { source: string; target: string }>(
        graph.lines.map(({ a, b }) => ({ source: a, target: b })),
      )
        .id(({ id }) => id)
        .distance(70),
    )
    .force('charge', forceManyBody().strength(-160).distanceMax(500))
    .force(
      'collide',
      forceCollide<Node>((node) => pointRadius(node) + 8),
    )
    // Pages without a link would drift away.
    .force('x', forceX(0).strength(0.06))
    .force('y', forceY(0).strength(0.06))
    .stop()
    // From places they had, the points only settle.
    .alpha(before.size ? 0.3 : 1)
    .tick(ticks)
  return new Map(nodes.map(({ id, x, y }) => [id, { x: x ?? 0, y: y ?? 0 }]))
}

/** How the drawing lies in its frame: shifted by `x`, `y`, enlarged by `scale`. */
export type View = { x: number; y: number; scale: number }

/** `fit`: how small a very large wiki may get to be seen whole; by hand it is not made that small. */
const SCALE = { fit: 0.01, min: 0.1, max: 4 }

/** The view that shows all places, with room for the titles, enlarged at most to life size. */
export function fitView(
  places: Iterable<Place>,
  width: number,
  height: number,
): View {
  const all = [...places]
  if (!all.length) return { x: width / 2, y: height / 2, scale: 1 }
  const xs = all.map(({ x }) => x)
  const ys = all.map(({ y }) => y)
  const [left, right] = [Math.min(...xs), Math.max(...xs)]
  const [top, bottom] = [Math.min(...ys), Math.max(...ys)]
  // Half a title beside the outer points, as far as the window has room for it.
  const [beside, above] = [Math.min(100, width / 4), 60]
  const scale = Math.max(
    SCALE.fit,
    Math.min(
      1,
      (width - 2 * beside) / Math.max(1, right - left),
      (height - 2 * above) / Math.max(1, bottom - top),
    ),
  )
  return {
    x: width / 2 - ((left + right) / 2) * scale,
    y: height / 2 - ((top + bottom) / 2) * scale,
    scale,
  }
}

/**
 * `view` enlarged by `factor`; what lies at `at` in the frame stays there. It gets no smaller than
 * the usual limit, or than `whole`, the scale at which everything is seen, if that is smaller.
 */
export function zoomView(
  view: View,
  factor: number,
  at: Place,
  whole: number = SCALE.min,
): View {
  // A view that is smaller already does not jump.
  const min = Math.min(SCALE.min, whole, view.scale)
  const scale = Math.min(SCALE.max, Math.max(min, view.scale * factor))
  const by = scale / view.scale
  return {
    x: at.x - (at.x - view.x) * by,
    y: at.y - (at.y - view.y) * by,
    scale,
  }
}
