// Part of `pnpm check:wiki` (spec 133, US3): which points and lines the graph has and where they go.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  fitView,
  placePoints,
  wikiGraph,
  zoomView,
} from '../src/lib/wiki/graph.ts'

const page = (id: string) => ({
  id,
  title: id,
  kind: 'concept' as const,
  trashed: false,
})
const pages = ['a', 'b', 'c', 'd'].map(page)

test('two pages that link to each other have one line, and strangers none', () => {
  const graph = wikiGraph(pages, [
    { from: 'b', to: 'a' },
    { from: 'a', to: 'b' },
    { from: 'b', to: 'c' },
    { from: 'c', to: 'elsewhere' },
    { from: 'd', to: 'd' },
  ])
  assert.deepEqual(graph.lines, [
    { a: 'a', b: 'b' },
    { a: 'b', b: 'c' },
  ])
  assert.deepEqual(
    graph.points.map(({ id, links }) => [id, links]),
    [
      ['a', 1],
      ['b', 2],
      ['c', 1],
      ['d', 0],
    ],
  )
})

test('around a page are its neighbours, with the links among them', () => {
  const edges = [
    { from: 'a', to: 'b' },
    { from: 'c', to: 'a' },
    { from: 'b', to: 'c' },
    { from: 'c', to: 'd' },
  ]
  const graph = wikiGraph(pages, edges, 'a')
  assert.deepEqual(
    graph.points.map(({ id }) => id),
    ['a', 'b', 'c'],
  )
  assert.equal(graph.lines.length, 3)
  assert.deepEqual(wikiGraph(pages, edges, 'gone').points, [])
})

test('every point has its own place, the same each time', () => {
  const graph = wikiGraph(pages, [{ from: 'a', to: 'b' }])
  const places = placePoints(graph)
  assert.deepEqual(placePoints(graph), places)
  const all = [...places.values()]
  assert.equal(all.length, 4)
  for (const [index, one] of all.entries())
    for (const other of all.slice(index + 1))
      assert.ok(Math.hypot(one.x - other.x, one.y - other.y) > 20)
})

test('the first view holds every place', () => {
  const places = [
    { x: -900, y: 0 },
    { x: 300, y: 2000 },
  ]
  const view = fitView(places, 800, 600)
  for (const { x, y } of places) {
    const shown = { x: x * view.scale + view.x, y: y * view.scale + view.y }
    assert.ok(shown.x >= 0 && shown.x <= 800, JSON.stringify(shown))
    assert.ok(shown.y >= 0 && shown.y <= 600, JSON.stringify(shown))
  }
  const row = [
    { x: 0, y: 0 },
    { x: 700, y: 0 },
  ]
  const side = fitView(row, 800, 600).x
  assert.ok(side >= 90, 'room for half a title beside the outer points')
  const wide = [
    { x: -4000, y: 0 },
    { x: 4000, y: 0 },
  ]
  const narrow = fitView(wide, 400, 600)
  assert.ok(-4000 * narrow.scale + narrow.x >= 0, 'also in a narrow window')
  assert.equal(fitView([{ x: 5, y: 5 }], 800, 600).scale, 1)
  assert.ok(fitView(places, 0, 0).scale > 0, 'also before the frame has a size')
})

test('what lies under the pointer stays there, within the limits', () => {
  const view = { x: 10, y: 20, scale: 1 }
  const at = { x: 110, y: 220 }
  const larger = zoomView(view, 2, at)
  assert.deepEqual(larger, { x: -90, y: -180, scale: 2 })
  assert.equal(zoomView(view, 1000, at).scale, 4)
  assert.equal(zoomView(view, 0.0001, at).scale, 0.1)
  const tiny = { ...view, scale: 0.05 }
  assert.equal(zoomView(tiny, 0.5, at).scale, 0.05, 'no jump from below')
  const nearer = zoomView(tiny, 1.4, at, 0.05)
  assert.equal(nearer.scale, 0.05 * 1.4)
  assert.equal(zoomView(nearer, 0.1, at, 0.05).scale, 0.05, 'back to all of it')
})
