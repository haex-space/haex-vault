<script setup lang="ts">
/**
 * The start page of the wiki (spec 133, US1, US3): every page by wiki, or the pages that carry a
 * tag or property, or what a search found, pages apart from claims (haex-brain FR-105). A search
 * looks among the pages of the label. Without any page it says what the wiki is for.
 */
import { toast } from 'vue-sonner'
import { labelOf, labelText } from '~/lib/wiki/label'
import { pagePath } from '~/lib/wiki/registry'
import { WIKI_TABLES } from '~/stores/wiki'
import type { WikiHits } from '~/lib/wiki/types'

const { t, locale } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()

const adding = ref(false)
const query = computed(() => (router.route.query.q ?? '').trim())
const label = computed(() => labelOf(router.route.query))
/** What is looked for, as one text; empty when nothing is. */
const wanted = computed(() =>
  query.value || label.value ? JSON.stringify([query.value, label.value]) : '',
)
/** What the last search found, with what it looked for; it is not shown for anything else. */
const found = shallowRef<{ wanted: string; hits: WikiHits } | null>(null)
const hits = computed(() =>
  found.value?.wanted === wanted.value ? found.value.hits : null,
)
const failed = ref(false)
let latest = 0

/** Reads the hits; an answer that a later search overtook is dropped. */
async function searchAsync() {
  const run = ++latest
  const asked = wanted.value
  if (!asked) {
    found.value = null
    failed.value = false
    return
  }
  try {
    const read = await store.searchAsync(query.value, label.value)
    if (run !== latest) return
    found.value = { wanted: asked, hits: read }
    failed.value = false
  } catch (error) {
    if (run !== latest) return
    toast.error(errString(error), { id: 'wiki-search-failed' })
    failed.value = true
  }
}

// The search before is overtaken now, not only when the next one starts.
watch(wanted, () => {
  latest++
  failed.value = false
})
watchDebounced(wanted, searchAsync, { debounce: 200 })
onMounted(searchAsync)
// The words of claims come in the language they were asked for.
watch(locale, searchAsync)
onVaultTablesChanged([...WIKI_TABLES], searchAsync)

const nothing = computed(
  () => hits.value && !hits.value.pages.length && !hits.value.claims.length,
)
</script>

<template>
  <section
    class="mx-auto flex w-full max-w-3xl flex-col gap-4 p-4"
    data-testid="wiki-home-view"
  >
    <template v-if="wanted">
      <div v-if="label" class="flex items-center gap-2">
        <h1
          class="min-w-0 text-lg font-semibold break-words"
          data-testid="wiki-label-shown"
        >
          {{ labelText(label) }}
        </h1>
        <UiButtonClose
          :label="t('wiki.label.clear')"
          size="icon-sm"
          data-testid="wiki-label-clear"
          @click="router.setQuery({ tag: null, key: null, value: null })"
        />
      </div>
      <WikiLoadFailed v-if="!hits && failed" @retry="searchAsync" />
      <p v-else-if="!hits" class="text-sm text-muted-foreground" role="status">
        {{ t('wiki.search.searching') }}
      </p>
      <p
        v-else-if="nothing"
        class="text-sm text-muted-foreground"
        role="status"
        data-testid="wiki-no-hits"
      >
        {{ t('wiki.search.none') }}
      </p>
      <SettingsGroup v-if="hits?.pages.length" :label="t('wiki.search.pages')">
        <SettingsRow
          v-for="hit in hits.pages"
          :key="hit.page.id"
          icon="lucide:file-text"
          :title="hit.page.title"
          :description="
            hit.kind === 'own_text' ? t('wiki.search.inOwnText') : undefined
          "
          :to="pagePath(hit.page.id)"
          data-testid="wiki-page-hit"
        />
      </SettingsGroup>
      <section v-if="hits?.claims.length" class="flex flex-col gap-2">
        <h2 class="px-1 text-sm font-semibold">
          {{ t('wiki.search.claims') }}
        </h2>
        <WikiClaimCard
          v-for="claim in hits.claims"
          :key="claim.id"
          :claim="claim"
          show-page
        />
      </section>
    </template>

    <WikiLoadFailed
      v-else-if="!store.loaded && store.lastError"
      @retry="store.reloadAsync"
    />
    <p v-else-if="!store.loaded" class="text-muted-foreground" role="status">
      {{ t('wiki.loading') }}
    </p>
    <div
      v-else-if="store.empty"
      class="flex flex-col gap-2"
      data-testid="wiki-empty"
    >
      <h1 class="text-lg font-semibold">{{ t('wiki.empty.title') }}</h1>
      <p class="text-muted-foreground">{{ t('wiki.empty.what') }}</p>
      <p class="text-muted-foreground">{{ t('wiki.empty.how') }}</p>
      <UiButton
        type="button"
        class="self-start"
        data-testid="wiki-empty-add"
        @click="adding = true"
      >
        {{ t('wiki.new.title') }}
      </UiButton>
    </div>

    <template v-else>
      <SettingsGroup
        v-for="wiki in store.wikis"
        :key="wiki.id"
        :label="wiki.name"
      >
        <SettingsRow
          v-for="page in wiki.pages"
          :key="page.id"
          icon="lucide:file-text"
          :title="page.title"
          :to="pagePath(page.id)"
          data-testid="wiki-page-row"
        />
      </SettingsGroup>
    </template>

    <!-- Apart from the empty state: a page added elsewhere meanwhile must not close it. -->
    <WikiNewPage v-model:open="adding" />
  </section>
</template>
