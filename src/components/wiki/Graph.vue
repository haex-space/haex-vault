<script setup lang="ts">
/**
 * The graph of a wiki (spec 133, US3): pages as points, their links as lines; a click opens the
 * page. With `?page=` it shows that page and those it is directly linked with. It is moved by
 * dragging and enlarged with the wheel or the buttons, and follows changes from anywhere.
 */
import { toast } from 'vue-sonner'
import {
  fitView,
  placePoints,
  pointRadius,
  wikiGraph,
  zoomView,
  type Place,
  type View,
} from '~/lib/wiki/graph'
import { graphPath, pagePath } from '~/lib/wiki/registry'
import type { WikiEdge } from '~/lib/wiki/types'

const { t } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()

const id = computed(() => router.route.params.id ?? '')
const wiki = computed(() => store.wikis.find((known) => known.id === id.value))
const around = computed(() => router.route.query.page ?? null)
const center = computed(() =>
  wiki.value?.pages.find((page) => page.id === around.value),
)

const edges = shallowRef<WikiEdge[] | null>(null)
const failed = ref(false)
let latest = 0

/** Reads the links; an answer that a later reading overtook is dropped. */
async function loadAsync() {
  const run = ++latest
  try {
    const read = await store.graphAsync(id.value)
    if (run !== latest) return
    edges.value = read
    failed.value = false
  } catch (error) {
    if (run !== latest) return
    failed.value = true
    toast.error(errString(error), { id: 'wiki-graph-load-failed' })
  }
}

const graph = computed(() =>
  edges.value && wiki.value
    ? wikiGraph(wiki.value.pages, edges.value, around.value)
    : null,
)
const places = shallowRef(new Map<string, Place>())
const lines = computed(() =>
  (graph.value?.lines ?? []).flatMap(({ a, b }) => {
    const [from, to] = [places.value.get(a), places.value.get(b)]
    return from && to ? [{ key: `${a} ${b}`, from, to }] : []
  }),
)
const points = computed(() =>
  (graph.value?.points ?? []).flatMap((point) => {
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

watch(
  [id, around],
  ([wanted], [before]) => {
    if (wanted !== before) {
      edges.value = null
      failed.value = false
      void loadAsync()
    }
    places.value = new Map()
    moved = false
  },
  { flush: 'sync' },
)
watch(graph, (shown, before) => {
  // Read again without a change: nothing is to move.
  if (JSON.stringify(shown) === JSON.stringify(before) && places.value.size)
    return
  places.value = shown ? placePoints(shown, places.value) : new Map()
  if (!moved) fit()
})
watch([width, height], () => {
  if (!moved) fit()
})
onMounted(loadAsync)
onVaultTablesChanged(['page*', 'removed_content'], loadAsync)

/** With many pages, the titles show only once there is room for them. */
const titled = computed(
  () => points.value.length <= 60 || view.value.scale >= 1,
)

function zoom(factor: number, at?: Place) {
  moved = true
  view.value = zoomView(
    view.value,
    factor,
    at ?? { x: width.value / 2, y: height.value / 2 },
  )
}

function onWheel(event: WheelEvent) {
  const box = frame.value?.getBoundingClientRect()
  if (!box) return
  zoom(Math.exp(-event.deltaY * 0.0015), {
    x: event.clientX - box.left,
    y: event.clientY - box.top,
  })
}

/** Where a drag began, with the view at that time. */
let drag: { pointer: number; x: number; y: number; view: View } | null = null
/** A click that ends a drag opens no page. */
let dragged = false

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0 || drag) return
  dragged = false
  drag = {
    pointer: event.pointerId,
    x: event.clientX,
    y: event.clientY,
    view: view.value,
  }
}

function onPointerMove(event: PointerEvent) {
  if (event.pointerId !== drag?.pointer) return
  const [x, y] = [event.clientX - drag.x, event.clientY - drag.y]
  if (!dragged && Math.hypot(x, y) < 5) return
  // Only now: a captured pointer would keep the click from the point.
  if (!dragged) frame.value?.setPointerCapture(event.pointerId)
  dragged = true
  moved = true
  view.value = { ...drag.view, x: drag.view.x + x, y: drag.view.y + y }
}

function onPointerEnd(event: PointerEvent) {
  if (event.pointerId === drag?.pointer) drag = null
}

function open(page: string) {
  if (!dragged) router.push(pagePath(page))
}
</script>

<template>
  <section
    class="flex min-h-0 flex-1 flex-col gap-2 p-4"
    data-testid="wiki-graph"
  >
    <p v-if="store.loaded && !wiki" class="text-muted-foreground" role="status">
      {{ t('wiki.graph.missing') }}
    </p>
    <WikiLoadFailed v-else-if="!edges && failed" @retry="loadAsync" />
    <WikiLoadFailed
      v-else-if="!store.loaded && store.lastError"
      @retry="store.reloadAsync"
    />
    <p v-else-if="!graph" class="text-muted-foreground" role="status">
      {{ t('wiki.loading') }}
    </p>
    <template v-else>
      <header class="flex flex-wrap items-center gap-2">
        <h1 class="min-w-0 flex-1 text-lg font-semibold break-words">
          {{
            center
              ? t('wiki.graph.around', { title: center.title })
              : t('wiki.graph.of', { name: wiki?.name })
          }}
        </h1>
        <UiButton
          v-if="around"
          type="button"
          variant="outline"
          size="sm"
          data-testid="wiki-graph-all"
          @click="router.push(graphPath(id))"
        >
          {{ t('wiki.graph.all') }}
        </UiButton>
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
      <p
        v-if="!lines.length"
        class="text-sm text-muted-foreground"
        role="status"
        data-testid="wiki-graph-no-links"
      >
        {{ t('wiki.graph.noLinks') }}
      </p>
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
              @click="open(point.id)"
              @keydown.enter="router.push(pagePath(point.id))"
            >
              <title>{{ point.title }}</title>
              <!-- Easier to hit than the point alone. -->
              <circle :r="point.radius + 8" fill="transparent" />
              <circle
                :r="point.radius"
                class="group-focus-visible:stroke-ring group-focus-visible:stroke-3"
                :class="
                  point.id === around
                    ? 'fill-primary'
                    : 'fill-muted-foreground group-hover:fill-primary'
                "
              />
              <text
                v-if="titled || point.id === around"
                text-anchor="middle"
                :y="point.radius + 14 / view.scale"
                :font-size="12 / view.scale"
                class="fill-foreground"
                aria-hidden="true"
              >
                {{
                  point.title.length > 28
                    ? `${point.title.slice(0, 27)}…`
                    : point.title
                }}
              </text>
            </g>
          </g>
        </svg>
      </div>
    </template>
  </section>
</template>
