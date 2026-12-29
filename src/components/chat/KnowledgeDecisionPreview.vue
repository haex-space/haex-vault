<script setup lang="ts">
/**
 * What the user is about to record in the knowledge base, inside the question before the call: the
 * new decision and an earlier one it replaces, above the two claims of the disagreement with their
 * sources;
 * or the source to rate or to copy; or the page to create. Says `ready` only once all of it is
 * shown, so nothing is approved unseen. `stillShown` reads a disagreement again before the answer
 * is sent: another turn may have decided it while the question was open.
 */
import { invoke } from '@tauri-apps/api/core'
import {
  shownDisagreement,
  type BrainDecisionTool,
  type DisagreementJson,
  type ShownDecision,
  type ShownDisagreement,
} from '~/lib/brain/decisionPreview'

const props = defineProps<{
  toolName: BrainDecisionTool
  toolInput: Record<string, unknown>
}>()

const emit = defineEmits<{ ready: [ready: boolean] }>()

const { t, d, locale } = useI18n()

const disagreement = ref<ShownDisagreement>()
const source = ref<string>()
const failed = ref(false)
const changed = ref(false)

const reasons = computed(() =>
  Array.isArray(props.toolInput.reasons)
    ? props.toolInput.reasons.map(String)
    : [],
)

async function load(): Promise<boolean> {
  if (props.toolName === 'brain_add_page') return true
  if (props.toolName === 'brain_decide') {
    const stored = await invoke<DisagreementJson | null>(
      'brain_disagreement_preview',
      { id: props.toolInput.disagreementId, language: locale.value },
    )
    // The second character of 1.5 as the language writes it.
    const decimal = new Intl.NumberFormat(locale.value).format(1.5).charAt(1)
    disagreement.value = stored
      ? shownDisagreement(props.toolInput, stored, decimal)
      : undefined
    return !!disagreement.value
  }
  source.value = await invoke<string>('brain_source_preview', {
    id: props.toolInput.sourceId,
  })
  return true
}

async function show(): Promise<boolean> {
  emit('ready', false)
  failed.value = false
  try {
    const loaded = await load()
    failed.value = !loaded
    emit('ready', loaded)
    return loaded
  } catch {
    disagreement.value = undefined
    failed.value = true
    return false
  }
}

// One instance per question (the parent keys it), so what it loads cannot belong to another one.
onMounted(show)

async function stillShown(): Promise<boolean> {
  if (props.toolName !== 'brain_decide') return true
  const before = JSON.stringify(disagreement.value)
  if (!(await show())) return false
  changed.value = JSON.stringify(disagreement.value) !== before
  return !changed.value
}

defineExpose({ stillShown })

function decisionText(decision: ShownDecision): string {
  return t(`chat.permission.knowledge.decision.${decision.kind}`, {
    letter: decision.letter ?? '',
    position: decision.position ?? '',
  })
}
</script>

<template>
  <div class="space-y-3 text-sm" data-testid="knowledge-decision-preview">
    <div v-if="failed" class="space-y-2">
      <p class="text-destructive">
        {{ t('chat.permission.knowledge.unreadable') }}
      </p>
      <UiButton size="sm" variant="outline" @click="show">
        {{ t('chat.permission.knowledge.retry') }}
      </UiButton>
    </div>
    <p v-else-if="changed" class="text-destructive" role="alert">
      {{ t('chat.permission.knowledge.changed') }}
    </p>

    <template v-if="disagreement">
      <div v-if="disagreement.previous" data-testid="previous-decision">
        <p class="text-muted-foreground">
          {{ t('chat.permission.knowledge.previous') }}
          <template v-if="disagreement.previous.at">
            ·
            {{ d(new Date(disagreement.previous.at), { dateStyle: 'medium' }) }}
          </template>
        </p>
        <p class="break-words">{{ decisionText(disagreement.previous) }}</p>
        <p v-if="disagreement.previous.reason" class="break-words">
          {{ disagreement.previous.reason }}
        </p>
      </div>

      <div>
        <p class="text-muted-foreground">
          {{ t('chat.permission.knowledge.next') }}
        </p>
        <p class="font-medium break-words">
          {{ decisionText(disagreement.next) }}
        </p>
        <p v-if="disagreement.next.reason" class="break-words">
          {{ disagreement.next.reason }}
        </p>
      </div>

      <section
        v-for="claim in disagreement.claims"
        :key="claim.letter"
        class="rounded border p-2"
        :class="{ 'border-primary': claim.trusted }"
      >
        <p class="text-muted-foreground">
          {{ t('chat.permission.knowledge.claim', { letter: claim.letter }) }}
          · {{ claim.page }}
        </p>
        <template v-if="claim.statement">
          <p class="font-medium break-words">
            <span v-if="claim.statement.negated" class="text-destructive">
              {{ t('chat.permission.knowledge.negated') }}
            </span>
            <span class="whitespace-pre-wrap">{{ claim.statement.text }}</span>
            <template v-if="claim.statement.order">
              {{
                t(
                  `chat.permission.knowledge.order.${claim.statement.order.relation}`,
                )
              }}
              {{ claim.statement.order.other }}
            </template>
          </p>
          <p v-if="claim.statement.hedges.length">
            {{ t('chat.permission.knowledge.hedged') }}
            {{
              claim.statement.hedges
                .map((hedge) => t(`chat.permission.knowledge.hedge.${hedge}`))
                .join(', ')
            }}
          </p>
          <p v-if="claim.statement.scope" class="break-words">
            {{ t('chat.permission.knowledge.scope') }}
            {{ claim.statement.scope }}
          </p>
          <p v-if="claim.statement.qualifiers" class="break-words">
            {{ t('chat.permission.knowledge.qualifiers') }}
            {{ claim.statement.qualifiers }}
          </p>
          <p v-if="claim.statement.holder" class="break-words">
            {{ t('chat.permission.knowledge.holder') }}
            {{ claim.statement.holder.name }}
            {{ claim.statement.holder.on }}
          </p>
        </template>
        <p v-else class="text-muted-foreground">
          {{ t('chat.permission.knowledge.contentRemoved') }}
        </p>
        <div v-for="(quote, index) in claim.quotes" :key="index">
          <template v-if="quote">
            <blockquote class="italic break-words whitespace-pre-wrap">
              „{{ quote.text }}“
            </blockquote>
            <p class="text-xs text-muted-foreground break-all">
              {{ quote.source }}
            </p>
          </template>
          <p v-else class="text-muted-foreground">
            {{ t('chat.permission.knowledge.quoteRemoved') }}
          </p>
        </div>
      </section>

      <p>
        <span class="text-muted-foreground">
          {{ t('chat.permission.knowledge.why') }}
        </span>
        {{ t(`chat.permission.knowledge.reason.${disagreement.reason}`) }}
        <template v-if="disagreement.explanation">
          {{ disagreement.explanation }}
        </template>
      </p>
    </template>

    <template v-else-if="source">
      <p class="break-all">{{ source }}</p>
      <p v-if="toolName === 'brain_rate_source'">
        {{ t('chat.permission.knowledge.rating') }}
        {{ t(`chat.permission.knowledge.level.${toolInput.level}`) }}
      </p>
      <ul v-if="reasons.length" class="list-disc pl-4">
        <li v-for="(reason, index) in reasons" :key="index">{{ reason }}</li>
      </ul>
    </template>

    <template v-else-if="toolName === 'brain_add_page'">
      <p class="font-medium break-words">{{ toolInput.title }}</p>
      <p>{{ t('chat.permission.knowledge.expert') }} {{ toolInput.expert }}</p>
      <p>
        {{ t('chat.permission.knowledge.pageKind') }}
        {{ t(`chat.permission.knowledge.kind.${toolInput.kind ?? 'concept'}`) }}
      </p>
    </template>
  </div>
</template>
