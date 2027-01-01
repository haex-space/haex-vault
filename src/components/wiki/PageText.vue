<script setup lang="ts">
/**
 * The text of one version of a page (spec 133, US1): links and claim marks lead on, an embedded
 * claim stands in its place as a card (haex-brain FR-110).
 */
import { openMarkdownLink } from '~/composables/useMarkdownLinks'
import { renderMarkdown } from '~/lib/markdown/render'
import { pageParser, pageParts } from '~/lib/wiki/text'
import type { ClaimEntry, ClaimState } from '~/lib/wiki/claims'
import type { WikiHead } from '~/lib/wiki/types'

const props = defineProps<{
  head: WikiHead
  entries: ReadonlyMap<string, ClaimEntry>
}>()

const emit = defineEmits<{
  page: [id: string]
  claim: [id: string]
  /** A link to a title that no page has. */
  missing: [title: string]
}>()

const { t } = useI18n()

function explain(number: number | null, state: ClaimState): string {
  const source =
    number === null
      ? t('wiki.text.unnumbered')
      : t('wiki.text.mark', { number })
  if (state === 'ok') return source
  return `${source}: ${t(`wiki.text.markState.${state}`)}`
}

const parts = computed(() => {
  const parser = pageParser(
    props.head,
    props.entries,
    explain,
    t('wiki.text.inTrash'),
  )
  return pageParts(props.head, props.entries).map((part) =>
    part.kind === 'claim'
      ? { ...part, entry: props.entries.get(part.id) }
      : { ...part, html: renderMarkdown(part.text, parser) },
  )
})

function onClick(event: MouseEvent) {
  const target = event.target as HTMLElement | null
  const link = target?.closest<HTMLElement>('a')
  const { wikiPage, wikiMissing, wikiClaim } = link?.dataset ?? {}
  if (wikiPage) emit('page', wikiPage)
  if (wikiMissing) emit('missing', wikiMissing)
  if (wikiClaim) emit('claim', wikiClaim)
  // Never lets a link navigate the window; opens an external one in the system.
  openMarkdownLink(event)
}
</script>

<template>
  <div class="flex flex-col gap-3">
    <template v-for="(part, index) in parts" :key="index">
      <WikiClaimCard
        v-if="part.kind === 'claim'"
        :claim="part.entry?.claim ?? null"
        :number="part.entry?.number"
        :data-claim-card="part.id"
        tabindex="-1"
      />
      <!-- eslint-disable vue/no-v-html -->
      <div
        v-else
        class="chat-markdown wiki-text"
        data-testid="wiki-text"
        @click="onClick"
        v-html="part.html"
      />
      <!-- eslint-enable vue/no-v-html -->
    </template>
  </div>
</template>

<style scoped>
.wiki-text :deep([data-wiki-missing]),
.wiki-text :deep([data-wiki-trashed]) {
  color: var(--muted-foreground);
  text-decoration: underline dotted;
}
</style>
