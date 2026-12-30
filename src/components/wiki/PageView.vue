<script setup lang="ts">
/**
 * One page of a wiki (spec 133, US1): its text, the claims it holds or references with their
 * sources, and the pages that link to it or mention it. While two devices changed the text apart,
 * every version is shown. The page follows changes from anywhere.
 */
import { toast } from 'vue-sonner'
import { claimEntries } from '~/lib/wiki/claims'
import { pagePath } from '~/lib/wiki/registry'
import { propertyRows, pageParts } from '~/lib/wiki/text'
import { WIKI_TABLES } from '~/stores/wiki'
import type { WikiHead, WikiPage } from '~/lib/wiki/types'

const { t, d } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()

const root = useTemplateRef<HTMLElement>('root')
const id = computed(() => router.route.params.id ?? '')
/** `undefined` while loading, `null` when there is no such page. */
const page = shallowRef<WikiPage | null>()

let latest = 0

/** Reads the page; an answer that a later reading overtook is dropped. */
async function loadAsync() {
  const run = ++latest
  if (!id.value) return
  try {
    const read = await store.pageAsync(id.value)
    if (run === latest) page.value = read
  } catch (error) {
    if (run === latest) toast.error(errString(error))
  }
}

watch(
  id,
  () => {
    page.value = undefined
    void loadAsync()
  },
  { immediate: true },
)
onVaultTablesChanged([...WIKI_TABLES], loadAsync)

const entries = computed(() =>
  claimEntries(page.value?.heads ?? [], page.value?.claims ?? []),
)

/** The claims below the text: all but those that stand in it as a card. */
const listed = computed(() => {
  const inText = new Set(
    (page.value?.heads ?? [])
      .flatMap((head) => pageParts(head, entries.value, () => ''))
      .flatMap((part) => (part.kind === 'claim' ? [part.id] : [])),
  )
  return [...entries.value.values()].filter((entry) => !inText.has(entry.id))
})

function versionLabel(head: WikiHead): string {
  return t('wiki.page.version', {
    author: t(`wiki.page.author.${head.author.kind}`),
    at: d(new Date(head.at), { dateStyle: 'medium', timeStyle: 'short' }),
  })
}

function showClaim(claim: string) {
  const card = root.value?.querySelector<HTMLElement>(
    `[data-claim-card="${CSS.escape(claim)}"]`,
  )
  card?.scrollIntoView({ block: 'center' })
  card?.focus({ preventScroll: true })
}

function showMissing(title: string) {
  toast.info(t('wiki.page.noSuchTitle', { title }))
}
</script>

<template>
  <div
    ref="root"
    class="mx-auto flex w-full max-w-3xl flex-col gap-6 p-4"
    data-testid="wiki-page"
  >
    <p
      v-if="page === null"
      class="text-muted-foreground"
      role="status"
      data-testid="wiki-page-missing"
    >
      {{ t('wiki.page.missing') }}
    </p>
    <template v-else-if="page">
      <header class="flex flex-col gap-1">
        <p v-if="page.wiki" class="text-sm text-muted-foreground">
          {{ page.wiki }}
        </p>
        <h1 class="text-2xl font-semibold break-words">
          {{ page.page.title }}
        </h1>
      </header>

      <p
        v-if="page.conflict"
        class="flex items-start gap-2 rounded-xl bg-muted p-4 text-sm"
        role="status"
        data-testid="wiki-conflict"
      >
        <Icon name="lucide:triangle-alert" class="mt-0.5 size-4 shrink-0" />
        {{ t('wiki.page.conflict') }}
      </p>

      <section
        v-for="head in page.heads"
        :key="head.id"
        class="flex flex-col gap-3"
        data-testid="wiki-version"
      >
        <h2 v-if="page.conflict" class="text-sm font-semibold">
          {{ versionLabel(head) }}
        </h2>
        <dl
          v-if="head.properties.length"
          class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm"
          data-testid="wiki-properties"
        >
          <template v-for="row in propertyRows(head.properties)" :key="row.key">
            <dt class="text-muted-foreground">{{ row.key }}</dt>
            <dd class="min-w-0 break-words">{{ row.values.join(', ') }}</dd>
          </template>
        </dl>
        <p v-if="head.own_text === null" class="text-muted-foreground">
          {{ t('wiki.page.textRemoved') }}
        </p>
        <WikiPageText
          v-else
          :head="head"
          :entries="entries"
          @page="router.push(pagePath($event))"
          @claim="showClaim"
          @missing="showMissing"
        />
        <p v-if="head.own_text?.trim()" class="text-xs text-muted-foreground">
          {{ t('wiki.page.ownNotes') }}
        </p>
      </section>
      <p
        v-if="!page.heads.length"
        class="text-sm text-muted-foreground"
        data-testid="wiki-no-text"
      >
        {{ t('wiki.page.noText') }}
      </p>

      <section
        v-if="listed.length"
        class="flex flex-col gap-2"
        data-testid="wiki-claims"
      >
        <h2 class="px-1 text-sm font-semibold">
          {{ t('wiki.page.claims') }}
        </h2>
        <WikiClaimCard
          v-for="entry in listed"
          :key="entry.id"
          :claim="entry.claim"
          :number="entry.number"
          :data-claim-card="entry.id"
          tabindex="-1"
        />
      </section>

      <SettingsGroup
        v-if="page.backlinks.length"
        :label="t('wiki.page.backlinks')"
      >
        <SettingsRow
          v-for="link in page.backlinks"
          :key="link.page.id"
          icon="lucide:link"
          :title="link.page.title"
          :to="pagePath(link.page.id)"
          data-testid="wiki-backlink"
        />
      </SettingsGroup>
      <SettingsGroup
        v-if="page.unlinked_mentions.length"
        :label="t('wiki.page.mentions')"
      >
        <SettingsRow
          v-for="mention in page.unlinked_mentions"
          :key="mention.id"
          icon="lucide:text-search"
          :title="mention.title"
          :to="pagePath(mention.id)"
          data-testid="wiki-mention"
        />
      </SettingsGroup>
    </template>
  </div>
</template>
