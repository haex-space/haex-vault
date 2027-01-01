<script setup lang="ts">
/**
 * The graph of a wiki (spec 133, US3): its pages and their links; a click opens the page. With
 * `?page=` it shows that page and those it is directly linked with. It follows changes from
 * anywhere.
 */
import { toast } from 'vue-sonner'
import { wikiGraph } from '~/lib/wiki/graph'
import { graphPath, pagePath } from '~/lib/wiki/registry'
import type { WikiEdge } from '~/lib/wiki/types'

const { t } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()

/** Empty when the tab is on its way to another place. */
const id = computed(() =>
  router.route.path.startsWith('/graph/') ? (router.route.params.id ?? '') : '',
)
const wiki = computed(() => store.wikis.find((known) => known.id === id.value))
/** The page it is narrowed to; one that is gone narrows nothing. */
const center = computed(() =>
  wiki.value?.pages.find((page) => page.id === router.route.query.page),
)
const around = computed(() => center.value?.id ?? null)

const edges = shallowRef<WikiEdge[] | null>(null)
const failed = ref(false)
let latest = 0

/** Reads the links; an answer that a later reading overtook is dropped. */
async function loadAsync() {
  const run = ++latest
  if (!id.value) return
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

/** Reads again what could not be read, the wikis included. */
function retry() {
  void loadAsync()
  if (store.failed) void store.reloadAsync()
}

const graph = computed(() =>
  edges.value && wiki.value
    ? wikiGraph(wiki.value.pages, edges.value, around.value)
    : null,
)
watch(
  id,
  () => {
    edges.value = null
    failed.value = false
    void loadAsync()
  },
  { flush: 'sync' },
)
onMounted(loadAsync)
onVaultTablesChanged(['page*', 'removed_content'], loadAsync)
</script>

<template>
  <section
    class="flex min-h-0 flex-1 flex-col gap-2 p-4"
    data-testid="wiki-graph"
  >
    <p v-if="store.loaded && !wiki" class="text-muted-foreground" role="status">
      {{ t('wiki.graph.missing') }}
    </p>
    <WikiLoadFailed v-else-if="!edges && failed" @retry="retry" />
    <WikiLoadFailed
      v-else-if="!store.loaded && store.failed"
      @retry="store.reloadAsync"
    />
    <p v-else-if="!graph" class="text-muted-foreground" role="status">
      {{ t('wiki.loading') }}
    </p>
    <WikiGraphDrawing
      v-if="graph"
      :key="`${id} ${around}`"
      :graph="graph"
      :center="around"
      @open="(page) => router.push(pagePath(page))"
    >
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
      <template v-if="!graph.lines.length" #note>
        <p
          class="text-sm text-muted-foreground"
          role="status"
          data-testid="wiki-graph-no-links"
        >
          {{ t('wiki.graph.noLinks') }}
        </p>
      </template>
    </WikiGraphDrawing>
  </section>
</template>
