<script setup lang="ts">
/**
 * The sidebar of the wiki (spec 133, US1, US3): the tags and properties in use, each leading to
 * the pages that carry it, and every wiki by name with its pages by title.
 */
import {
  labelLocation,
  labelOf,
  labelText,
  type WikiLabel,
} from '~/lib/wiki/label'
import { graphPath, pagePath, TRASH_PATH } from '~/lib/wiki/registry'

const emit = defineEmits<{ navigated: [] }>()

const { t } = useI18n()
const router = useTabRouter()
const store = useWikiStore()

const activePage = computed(() =>
  router.route.path.startsWith('/page/') ? router.route.params.id : null,
)

/** The label the start page shows pages of. */
const activeLabel = computed(() =>
  router.route.path === '/' ? labelOf(router.route.query) : null,
)

/** Whether the wikis or labels could not be read and the view shown does not offer to try again. */
const failed = computed(
  () =>
    store.failed &&
    (store.loaded ||
      (router.route.path !== '/' && !router.route.path.startsWith('/graph/')) ||
      Boolean(activeLabel.value || router.route.query.q?.trim())),
)

const same = (label: WikiLabel) =>
  JSON.stringify(label) === JSON.stringify(activeLabel.value)

/** The labels in two lists that fold, above the pages, so a long list of pages hides neither. */
const groups = computed(() =>
  [
    {
      kind: 'tag' as const,
      icon: 'lucide:tag',
      rows: store.labels.tags.map(({ tag, pages }) => ({
        label: { kind: 'tag' as const, tag },
        pages,
      })),
    },
    {
      kind: 'property' as const,
      icon: 'lucide:list-filter',
      rows: store.labels.properties.map(({ key, value, pages }) => ({
        label: { kind: 'property' as const, key, value },
        pages,
      })),
    },
  ].filter(({ rows }) => rows.length),
)
const unfolded = reactive({ tag: false, property: false })
watch(
  () => activeLabel.value?.kind,
  (kind) => {
    if (kind) unfolded[kind] = true
  },
  { immediate: true },
)

function go(path: Parameters<typeof router.push>[0]) {
  router.push(path)
  emit('navigated')
}
</script>

<template>
  <nav
    class="flex h-full min-h-0 flex-col gap-3 overflow-y-auto p-2"
    :aria-label="t('wiki.title')"
  >
    <SidebarRow
      icon="lucide:book-open"
      :active="router.route.path === '/' && !activeLabel"
      data-testid="wiki-home"
      @click="go('/')"
    >
      {{ t('wiki.sidebar.all') }}
    </SidebarRow>
    <WikiLoadFailed v-if="failed" class="px-3" @retry="store.reloadAsync" />
    <section v-if="groups.length" class="flex flex-col gap-0.5">
      <template v-for="group in groups" :key="group.kind">
        <SidebarRow
          :icon="group.icon"
          :aria-expanded="unfolded[group.kind]"
          :data-testid="`wiki-labels-${group.kind}`"
          @click="unfolded[group.kind] = !unfolded[group.kind]"
        >
          {{ t(`wiki.label.${group.kind}`) }}
          <template #trailing>
            <Icon
              :name="
                unfolded[group.kind]
                  ? 'lucide:chevron-down'
                  : 'lucide:chevron-right'
              "
              class="size-4 shrink-0"
            />
          </template>
        </SidebarRow>
        <ul v-if="unfolded[group.kind]" class="flex flex-col gap-0.5 pl-6">
          <li v-for="row in group.rows" :key="JSON.stringify(row.label)">
            <SidebarRow
              :active="same(row.label)"
              data-testid="wiki-label"
              @click="go(labelLocation(row.label))"
            >
              {{ labelText(row.label) }}
              <template #trailing>
                <span class="text-xs text-muted-foreground">{{
                  row.pages
                }}</span>
              </template>
            </SidebarRow>
          </li>
        </ul>
      </template>
    </section>
    <section
      v-for="wiki in store.wikis"
      :key="wiki.id"
      class="flex flex-col gap-1"
      data-testid="wiki-group"
    >
      <div class="flex items-center gap-1 pl-3">
        <h2 class="min-w-0 flex-1 text-sm font-semibold break-words">
          {{ wiki.name }}
        </h2>
        <UiButtonIcon
          v-if="wiki.pages.length"
          :label="t('wiki.graph.of', { name: wiki.name })"
          size="icon-sm"
          data-testid="wiki-graph-open"
          @click="go(graphPath(wiki.id))"
          ><Icon name="lucide:waypoints" class="size-4"
        /></UiButtonIcon>
      </div>
      <ul class="flex flex-col gap-0.5">
        <li v-for="page in wiki.pages" :key="page.id">
          <SidebarRow
            icon="lucide:file-text"
            :active="activePage === page.id"
            data-testid="wiki-page-link"
            @click="go(pagePath(page.id))"
          >
            {{ page.title }}
          </SidebarRow>
        </li>
      </ul>
    </section>
    <SidebarRow
      icon="lucide:trash-2"
      :active="router.route.path === TRASH_PATH"
      data-testid="wiki-trash-open"
      @click="go(TRASH_PATH)"
    >
      {{ t('wiki.trash.title') }}
    </SidebarRow>
  </nav>
</template>
