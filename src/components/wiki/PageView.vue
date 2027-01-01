<script setup lang="ts">
/**
 * One page of a wiki (spec 133, US1): its text, the claims it holds or references with their
 * sources, and the pages that link to it or mention it. While two devices changed the text apart,
 * every version is shown. The page follows changes from anywhere.
 */
import { claimEntries } from '~/lib/wiki/claims'
import { labelLocation, type WikiLabel } from '~/lib/wiki/label'
import { editPath, graphPath, historyPath, pagePath } from '~/lib/wiki/registry'
import { propertyRows, pageParts } from '~/lib/wiki/text'
import type { WikiPageRef } from '~/lib/wiki/types'

const { t } = useI18n()
const router = useTabRouter()

const root = useTemplateRef<HTMLElement>('root')
const { id, page, failed, loadAsync } = useWikiPage()
const drafts = useWikiDraftsStore()
const store = useWikiStore()
/** The id of the wiki the page is in. */
const wikiId = computed(
  () =>
    store.wikis.find(({ pages }) =>
      pages.some((known) => known.id === page.value?.page.id),
    )?.id,
)
const versionLabel = useWikiVersionLabel()

const adding = ref(false)
/** The title a link names that no page has. */
const missingTitle = ref('')
const proposing = ref(false)
const renaming = ref(false)
const trashing = ref(false)
/** The page a statement is offered for: it stays when the page is gone, with what was typed. */
const proposeTo = shallowRef<{ wiki: string; page: WikiPageRef } | null>(null)
watch(id, () => {
  proposing.value = false
  renaming.value = false
  trashing.value = false
})

function propose() {
  if (!page.value) return
  proposeTo.value = { wiki: page.value.wiki ?? '', page: page.value.page }
  proposing.value = true
}

/** Shows every page that carries `label`. */
const showLabel = (label: WikiLabel) => router.push(labelLocation(label))
const unsaved = computed(
  () => page.value != null && drafts.unsaved(page.value.page.id),
)

/** The claims that count now and would rest with the page. */
const resting = computed(
  () =>
    page.value?.claims.filter(({ status }) => status !== 'retired').length ?? 0,
)

const entries = computed(() =>
  claimEntries(page.value?.heads ?? [], page.value?.claims ?? []),
)

/** The claims below the text: all but those that stand in it as a card. */
const listed = computed(() => {
  const inText = new Set(
    (page.value?.heads ?? [])
      .flatMap((head) => pageParts(head, entries.value))
      .flatMap((part) => (part.kind === 'claim' ? [part.id] : [])),
  )
  return [...entries.value.values()].filter((entry) => !inText.has(entry.id))
})

/** Leads to the card of `claim`: the one in the same version of the text, if it stands there. */
function showClaim(claim: string, version: string) {
  const selector = `[data-claim-card="${CSS.escape(claim)}"]`
  const card =
    root.value?.querySelector<HTMLElement>(
      `[data-version="${CSS.escape(version)}"] ${selector}`,
    ) ?? root.value?.querySelector<HTMLElement>(selector)
  card?.scrollIntoView({ block: 'center' })
  card?.focus({ preventScroll: true })
}

function addMissing(title: string) {
  missingTitle.value = title
  adding.value = true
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
    <WikiLoadFailed v-else-if="!page && failed" @retry="loadAsync" />
    <p
      v-else-if="page === undefined"
      class="text-muted-foreground"
      role="status"
    >
      {{ t('wiki.loading') }}
    </p>
    <template v-else-if="page">
      <header class="flex flex-col gap-1">
        <p v-if="page.wiki" class="text-sm text-muted-foreground">
          {{ page.wiki }}
        </p>
        <h1 class="text-2xl font-semibold break-words">
          {{ page.page.title }}
        </h1>
        <div class="flex flex-wrap gap-2 pt-2">
          <UiButton
            v-if="!page.page.trashed"
            type="button"
            data-testid="wiki-edit"
            @click="router.push(editPath(page.page.id))"
          >
            {{ t(page.conflict ? 'wiki.page.merge' : 'wiki.page.edit') }}
          </UiButton>
          <UiButton
            v-if="!page.page.trashed"
            type="button"
            variant="outline"
            data-testid="wiki-propose-open"
            @click="propose"
          >
            {{ t('wiki.propose.title') }}
          </UiButton>
          <UiButton
            v-if="page.heads.length"
            type="button"
            variant="outline"
            data-testid="wiki-history-open"
            @click="router.push(historyPath(page.page.id))"
          >
            {{ t('wiki.history.title') }}
          </UiButton>
          <UiButton
            v-if="wikiId"
            type="button"
            variant="outline"
            data-testid="wiki-page-graph"
            @click="router.push(graphPath(wikiId, page.page.id))"
          >
            {{ t('wiki.graph.links') }}
          </UiButton>
          <ShadcnDropdownMenu v-if="!page.page.trashed">
            <ShadcnDropdownMenuTrigger as-child>
              <UiButtonMenu
                :label="t('wiki.page.more')"
                data-testid="wiki-page-menu"
              />
            </ShadcnDropdownMenuTrigger>
            <ShadcnDropdownMenuContent align="end">
              <ShadcnDropdownMenuItem
                data-testid="wiki-page-rename"
                @select="renaming = true"
              >
                <Icon name="lucide:pencil" class="size-4" />
                {{ t('wiki.rename.action') }}
              </ShadcnDropdownMenuItem>
              <ShadcnDropdownMenuItem
                data-testid="wiki-page-trash"
                @select="trashing = true"
              >
                <Icon name="lucide:trash-2" class="size-4" />
                {{ t('wiki.trash.move') }}
              </ShadcnDropdownMenuItem>
            </ShadcnDropdownMenuContent>
          </ShadcnDropdownMenu>
        </div>
      </header>

      <WikiTrashNotice v-if="page.page.trashed" :page="page.page.id" />

      <p
        v-if="unsaved"
        class="rounded-xl bg-muted p-4 text-sm"
        role="status"
        data-testid="wiki-unsaved"
      >
        {{ t(page.page.trashed ? 'wiki.trash.draft' : 'wiki.page.unsaved') }}
      </p>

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
        :data-version="head.id"
        data-testid="wiki-version"
      >
        <h2 v-if="page.conflict" class="text-sm font-semibold">
          {{ versionLabel(head) }}
        </h2>
        <dl
          v-if="head.properties.length"
          class="grid grid-cols-[fit-content(40%)_1fr] gap-x-4 gap-y-1 text-sm"
          data-testid="wiki-properties"
        >
          <template v-for="row in propertyRows(head.properties)" :key="row.key">
            <dt class="min-w-0 wrap-anywhere text-muted-foreground">
              {{ row.key }}
            </dt>
            <dd class="flex min-w-0 flex-wrap gap-x-3">
              <UiButton
                v-for="(value, index) in row.values"
                :key="index"
                type="button"
                variant="plain"
                size="none"
                class="h-auto max-w-full min-w-0 p-0 wrap-anywhere underline-offset-4 hover:underline"
                data-testid="wiki-page-property"
                @click="showLabel({ kind: 'property', key: row.key, value })"
              >
                {{ value || '–' }}
              </UiButton>
            </dd>
          </template>
        </dl>
        <ul v-if="head.tags.length" class="flex flex-wrap gap-2">
          <li v-for="tag in head.tags" :key="tag" class="max-w-full min-w-0">
            <UiButton
              type="button"
              variant="secondary"
              size="sm"
              class="max-w-full"
              data-testid="wiki-page-tag"
              @click="showLabel({ kind: 'tag', tag })"
            >
              <span class="truncate">#{{ tag }}</span>
            </UiButton>
          </li>
        </ul>
        <p v-if="head.own_text === null" class="text-muted-foreground">
          {{ t('wiki.page.textRemoved') }}
        </p>
        <WikiPageText
          v-else
          :head="head"
          :entries="entries"
          @page="router.push(pagePath($event))"
          @claim="showClaim($event, head.id)"
          @missing="addMissing"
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

      <WikiRenamePage v-model:open="renaming" :page="page.page" />
      <WikiTrashPage
        v-model:open="trashing"
        :page="page.page"
        :claims="resting"
        :unsaved="unsaved"
      />
    </template>

    <!-- Apart from the page: one that is gone meanwhile must not close them. -->
    <WikiProposeStatement
      v-if="proposeTo"
      :key="proposeTo.page.id"
      v-model:open="proposing"
      :wiki="proposeTo.wiki"
      :page="proposeTo.page"
    />
    <WikiNewPage
      v-model:open="adding"
      :preset-title="missingTitle"
      :preset-wiki="page?.wiki ?? undefined"
    />
  </div>
</template>
