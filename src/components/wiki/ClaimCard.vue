<script setup lang="ts">
/**
 * A claim of the knowledge base with what it rests on (haex-brain FR-110): the statement in words,
 * what to know before relying on it, its credibility, and every quote with its source. `claim` is
 * `null` for a claim that is not on this device.
 */
import { openMarkdownLink } from '~/composables/useMarkdownLinks'
import { isOpenableLink } from '~/lib/markdown/policy'
import { claimState } from '~/lib/wiki/claims'
import { pagePath } from '~/lib/wiki/registry'
import type { WikiClaim, WikiQuote } from '~/lib/wiki/types'

const props = defineProps<{
  claim: WikiClaim | null
  /** The number of its marks in the text. */
  number?: number | null
  /** Names the page the claim belongs to and leads there. */
  showPage?: boolean
}>()

const { t, d } = useI18n()
const statementOf = useShownStatement()
const router = useTabRouter()

const state = computed(() => claimState(props.claim))

const statement = computed(() =>
  props.claim ? statementOf(props.claim.content) : null,
)

const quotes = computed(() =>
  (props.claim?.quotes ?? []).map((quote) =>
    'removed' in quote ? null : (quote as WikiQuote),
  ),
)

const day = (at: string) => d(new Date(at), { dateStyle: 'medium' })

const expiredSince = computed(() => {
  const freshness = props.claim?.freshness
  return freshness?.state === 'expired' ? day(freshness.since) : ''
})

/** What to know before relying on the claim; its age is said next to anything worse. */
const notices = computed(() => {
  const aged = expiredSince.value && props.claim?.content
  const said = new Set([state.value, ...(aged ? ['expired' as const] : [])])
  said.delete('ok')
  return [...said]
})
</script>

<template>
  <article
    class="flex flex-col gap-2 rounded-xl bg-muted p-4 text-sm"
    :data-claim-state="state"
    data-testid="wiki-claim"
  >
    <div class="flex items-baseline gap-2">
      <span v-if="number" class="text-muted-foreground">[{{ number }}]</span>
      <div class="min-w-0 flex-1">
        <BrainStatement v-if="statement" :statement="statement" />
        <p v-else-if="statement === undefined" class="text-muted-foreground">
          {{ t('wiki.claim.unreadable') }}
        </p>
      </div>
    </div>

    <p
      v-for="notice in notices"
      :key="notice"
      class="flex items-start gap-2 font-medium"
      data-testid="wiki-claim-notice"
    >
      <Icon name="lucide:triangle-alert" class="mt-0.5 size-4 shrink-0" />
      {{ t(`wiki.claim.state.${notice}`, { date: expiredSince }) }}
    </p>

    <template v-if="claim">
      <figure
        v-for="(quote, index) in quotes"
        :key="index"
        class="flex flex-col gap-1"
      >
        <template v-if="quote">
          <blockquote
            v-if="quote.text"
            class="border-l-2 pl-3 break-words whitespace-pre-wrap italic"
          >
            {{ quote.text }}
          </blockquote>
          <p v-else class="text-muted-foreground">
            {{ t('wiki.claim.withheld') }}
          </p>
          <figcaption class="text-xs text-muted-foreground">
            <a
              v-if="isOpenableLink(quote.source.locator)"
              :href="quote.source.locator"
              class="break-all underline"
              @click="openMarkdownLink"
              >{{ quote.source.locator }}</a
            >
            <span v-else class="break-all">{{ quote.source.locator }}</span>
            <template v-if="quote.page">
              · {{ t('wiki.claim.pageNumber', { page: quote.page }) }}
            </template>
            ·
            {{
              t('wiki.claim.retrieved', {
                date: day(quote.version.retrieved_at),
              })
            }}
          </figcaption>
        </template>
        <p v-else class="text-muted-foreground">
          {{ t('chat.permission.knowledge.quoteRemoved') }}
        </p>
      </figure>

      <WikiDisagreement
        v-for="disagreement in claim.disagreements"
        :key="disagreement.id"
        :claim="claim"
        :disagreement="disagreement.id"
      />

      <p class="text-xs text-muted-foreground">
        {{
          t('wiki.claim.credibility', {
            level: t(
              `chat.permission.knowledge.level.${claim.credibility.level}`,
            ),
          })
        }}
        ·
        {{
          t(
            'wiki.claim.sources',
            { count: claim.credibility.independent_sources },
            claim.credibility.independent_sources,
          )
        }}
      </p>
      <UiButton
        v-if="showPage"
        type="button"
        variant="link"
        class="h-auto self-start p-0 whitespace-normal"
        data-testid="wiki-claim-page"
        @click="router.push(pagePath(claim.page.id))"
      >
        {{ t('wiki.claim.page', { title: claim.page.title }) }}
      </UiButton>
    </template>
  </article>
</template>
