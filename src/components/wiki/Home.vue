<script setup lang="ts">
/**
 * The start page of the wiki (spec 133, US1): every page by wiki, or what a search found, pages
 * apart from claims (haex-brain FR-105). Without any page it says what the wiki is for.
 */
import { toast } from 'vue-sonner'
import { pagePath } from '~/lib/wiki/registry'
import { WIKI_TABLES } from '~/stores/wiki'
import type { WikiHits } from '~/lib/wiki/types'

const { t } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()

const adding = ref(false)
const query = computed(() => (router.route.query.q ?? '').trim())
const hits = shallowRef<WikiHits | null>(null)
let latest = 0

/** Reads the hits; an answer that a later search overtook is dropped. */
async function searchAsync() {
  const run = ++latest
  if (!query.value) {
    hits.value = null
    return
  }
  try {
    const found = await store.searchAsync(query.value)
    if (run === latest) hits.value = found
  } catch (error) {
    if (run === latest) toast.error(errString(error))
  }
}

watchDebounced(query, searchAsync, { debounce: 200 })
onMounted(searchAsync)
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
    <template v-if="query">
      <p
        v-if="nothing"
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
      <WikiNewPage v-model:open="adding" />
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
  </section>
</template>
