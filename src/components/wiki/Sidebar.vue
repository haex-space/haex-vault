<script setup lang="ts">
/** The sidebar of the wiki (spec 133, US1): every wiki by name with its pages by title. */
import { pagePath } from '~/lib/wiki/registry'

const emit = defineEmits<{ navigated: [] }>()

const { t } = useI18n()
const router = useTabRouter()
const store = useWikiStore()

const activePage = computed(() =>
  router.route.path.startsWith('/page/') ? router.route.params.id : null,
)

function go(path: string) {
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
      :active="router.route.path === '/'"
      data-testid="wiki-home"
      @click="go('/')"
    >
      {{ t('wiki.sidebar.all') }}
    </SidebarRow>
    <section
      v-for="wiki in store.wikis"
      :key="wiki.id"
      class="flex flex-col gap-1"
      data-testid="wiki-group"
    >
      <h2 class="px-3 text-sm font-semibold break-words">{{ wiki.name }}</h2>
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
  </nav>
</template>
