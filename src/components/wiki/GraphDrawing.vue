<script setup lang="ts">
/**
 * Pages as points and their links as lines (spec 133, US3), with the buttons that enlarge it beside
 * what the slot holds and the slot `note` below them. It is moved by dragging, enlarged with the wheel, two fingers or the
 * buttons, and opens a point by click or Enter. A change of `graph` moves little and keeps the view
 * the user chose; for another graph, give it another `key`.
 */
import {
  fitView,
  placePoints,
  pointRadius,
  zoomView,
  type WikiGraph,
  type Place,
  type View,
} from '~/lib/wiki/graph'

const props = defineProps<{
  graph: WikiGraph
  /** The point that stands out; its title always shows. */
  center: string | null
}>()

const emit = defineEmits<{ open: [id: string] }>()

const { t } = useI18n()

const places = shallowRef(new Map<string, Place>())
const lines = computed(() =>
  props.graph.lines.flatMap(({ a, b }) => {
    const [from, to] = [places.value.get(a), places.value.get(b)]
    return from && to ? [{ key: `${a} ${b}`, from, to }] : []
  }),
)
const points = computed(() =>
  props.graph.points.flatMap((point) => {
    const place = places.value.get(point.id)
    return place ? [{ ...point, place, radius: pointRadius(point) }] : []
  }),
)

const frame = useTemplateRef<HTMLElement>('frame')
const { width, height } = useElementSize(frame)
const view = ref<View>({ x: 0, y: 0, scale: 1 })
/** Whether the user moved or enlarged it; until then all points stay in sight. */
let moved = false

function fit() {
  moved = false
  view.value = fitView(places.value.values(), width.value, height.value)
}

/** Which pages and links it shows, in whatever order they were read. */
const shape = (of: WikiGraph) =>
  JSON.stringify([
    of.points.map((point) => point.id).sort(),
    of.lines.map(({ a, b }) => `${a} ${b}`).sort(),
  ])

watch(
  () => props.graph,
  (shown, before) => {
    // The same pages and links, read again or with another title: nothing is to move.
    if (before && shape(shown) === shape(before)) return
    places.value = placePoints(shown, places.value)
    if (!moved) fit()
  },
  { immediate: true },
)
watch([width, height], () => {
  if (!moved) fit()
})

/** Cut between code points, so no emoji of one becomes a broken character. */
function shortTitle(title: string) {
  const characters = Array.from(title)
  return characters.length > 28 ? `${characters.slice(0, 27).join('')}…` : title
}

/** With many pages, the titles show only once there is room for them. */
const titled = computed(
  () => points.value.length <= 60 || view.value.scale >= 1,
)

function zoom(factor: number, at?: Place) {
  const next = zoomView(
    view.value,
    factor,
    at ?? { x: width.value / 2, y: height.value / 2 },
    // A very large wiki can be made as small again as it was seen whole.
    fitView(places.value.values(), width.value, height.value).scale,
  )
  if (next.scale === view.value.scale) return
  moved = true
  view.value = next
}

function onWheel(event: WheelEvent) {
  const box = frame.value?.getBoundingClientRect()
  if (!box) return
  zoom(Math.exp(-event.deltaY * 0.0015), {
    x: event.clientX - box.left,
    y: event.clientY - box.top,
  })
}

/** Where the pointers that hold the drawing were last: one moves it, two also enlarge it. */
const held = new Map<number, Place>()
/** A click that ends a drag opens no page. */
let dragged = false

function onPointerDown(event: PointerEvent) {
  // The first finger or the mouse starts anew: a release elsewhere was not told here.
  if (event.isPrimary) held.clear()
  if (event.button !== 0 || held.size > 1) return
  if (!held.size) dragged = false
  held.set(event.pointerId, { x: event.clientX, y: event.clientY })
}

function onPointerMove(event: PointerEvent) {
  const before = held.get(event.pointerId)
  const box = frame.value?.getBoundingClientRect()
  if (!before || !box) return
  // Released outside, before the pointer was captured.
  if (!(event.buttons & 1)) {
    held.delete(event.pointerId)
    return
  }
  const now = { x: event.clientX, y: event.clientY }
  const [x, y] = [now.x - before.x, now.y - before.y]
  // A finger is less steady than a mouse when it taps.
  const still = event.pointerType === 'mouse' ? 5 : 12
  if (!dragged && Math.hypot(x, y) < still) return
  // Only now: a captured pointer would keep the click from the point.
  frame.value?.setPointerCapture(event.pointerId)
  dragged = true
  moved = true
  held.set(event.pointerId, now)
  const { scale } = view.value
  const by = 1 / held.size
  view.value = { x: view.value.x + x * by, y: view.value.y + y * by, scale }
  const other = [...held].find(([pointer]) => pointer !== event.pointerId)?.[1]
  if (!other) return
  const apart = (of: Place) => Math.hypot(of.x - other.x, of.y - other.y)
  zoom(Math.max(1, apart(now)) / Math.max(1, apart(before)), {
    x: (now.x + other.x) / 2 - box.left,
    y: (now.y + other.y) / 2 - box.top,
  })
}

function onPointerEnd(event: PointerEvent) {
  held.delete(event.pointerId)
}

/** Brings a point into sight that the keyboard reached outside the frame; a pressed one stays. */
function reveal(event: FocusEvent, { x, y }: Place) {
  // The browser scrolls the frame to a focused point on its own.
  frame.value?.scrollTo(0, 0)
  if (!(event.target as Element).matches(':focus-visible')) return
  const { scale } = view.value
  const [left, top] = [x * scale + view.value.x, y * scale + view.value.y]
  if (left >= 0 && top >= 0 && left <= width.value && top <= height.value)
    return
  moved = true
  view.value = {
    x: width.value / 2 - x * scale,
    y: height.value / 2 - y * scale,
    scale,
  }
}

function open(event: MouseEvent, page: string) {
  // A click without a pointer, as assistive technology sends it, ends no drag.
  if (!dragged || event.detail === 0) emit('open', page)
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <header class="flex flex-wrap items-center gap-2">
      <slot />
      <UiButtonIcon
        :label="t('wiki.graph.smaller')"
        data-testid="wiki-graph-smaller"
        @click="zoom(1 / 1.4)"
        ><Icon name="lucide:zoom-out"
      /></UiButtonIcon>
      <UiButtonIcon
        :label="t('wiki.graph.larger')"
        data-testid="wiki-graph-larger"
        @click="zoom(1.4)"
        ><Icon name="lucide:zoom-in"
      /></UiButtonIcon>
      <UiButtonIcon
        :label="t('wiki.graph.fit')"
        data-testid="wiki-graph-fit"
        @click="fit"
        ><Icon name="lucide:maximize"
      /></UiButtonIcon>
    </header>
    <slot name="note" />
    <div
      ref="frame"
      class="min-h-60 flex-1 cursor-grab touch-none overflow-hidden rounded-xl bg-muted/40 select-none active:cursor-grabbing"
      data-testid="wiki-graph-frame"
      @wheel.prevent="onWheel"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerEnd"
      @pointercancel="onPointerEnd"
    >
      <svg class="size-full" role="group" :aria-label="t('wiki.graph.title')">
        <g :transform="`translate(${view.x} ${view.y}) scale(${view.scale})`">
          <line
            v-for="line in lines"
            :key="line.key"
            :x1="line.from.x"
            :y1="line.from.y"
            :x2="line.to.x"
            :y2="line.to.y"
            class="stroke-muted-foreground/50"
            vector-effect="non-scaling-stroke"
            data-testid="wiki-graph-line"
          />
          <g
            v-for="point in points"
            :key="point.id"
            :transform="`translate(${point.place.x} ${point.place.y})`"
            class="group cursor-pointer outline-none"
            role="link"
            tabindex="0"
            :aria-label="point.title"
            data-testid="wiki-graph-point"
            @click="open($event, point.id)"
            @focus="reveal($event, point.place)"
            @keydown.enter="emit('open', point.id)"
          >
            <title>{{ point.title }}</title>
            <!-- Easier to hit than the point alone. -->
            <circle :r="point.radius + 8" fill="transparent" />
            <circle
              :r="point.radius"
              vector-effect="non-scaling-stroke"
              class="group-focus-visible:stroke-ring group-focus-visible:stroke-3"
              :class="
                point.id === center
                  ? 'fill-primary'
                  : 'fill-muted-foreground group-hover:fill-primary'
              "
            />
            <text
              v-if="titled || point.id === center"
              text-anchor="middle"
              :y="point.radius + 14 / view.scale"
              :font-size="12 / view.scale"
              class="fill-foreground"
              aria-hidden="true"
            >
              {{ shortTitle(point.title) }}
            </text>
          </g>
        </g>
      </svg>
    </div>
  </div>
</template>
