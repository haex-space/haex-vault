<script setup lang="ts">
/**
 * The claim an open disagreement sets against `claim` (spec 133, US1): what it says and why the two
 * do not fit, below its own quotes.
 */
import { pagePath } from '~/lib/wiki/registry'
import type { WikiClaim, WikiDisagreement } from '~/lib/wiki/types'

const props = defineProps<{ claim: WikiClaim; disagreement: string }>()

const { t } = useI18n()
const statementOf = useShownStatement()
const router = useTabRouter()
const store = useWikiStore()

const read = shallowRef<WikiDisagreement | null>()
let latest = 0

// The claim is a new object whenever its page or search was read again.
watch(
  () => props.claim,
  async () => {
    const run = ++latest
    const found = await store
      .disagreementAsync(props.disagreement)
      .catch(() => null)
    if (run === latest) read.value = found
  },
  { immediate: true },
)

const other = computed(() =>
  read.value?.claims.find(({ id }) => id !== props.claim.id),
)
const statement = computed(() =>
  other.value ? statementOf(other.value.content) : null,
)
</script>

<template>
  <div
    v-if="read !== undefined"
    class="flex flex-col gap-1 border-l-2 pl-3"
    data-testid="wiki-disagreement"
  >
    <p class="text-xs text-muted-foreground">{{ t('wiki.claim.against') }}</p>
    <BrainStatement v-if="statement" :statement="statement" />
    <p v-else class="text-muted-foreground">
      {{ t('wiki.claim.otherUnreadable') }}
    </p>
    <p v-if="read" class="text-xs text-muted-foreground">
      {{ t(`chat.permission.knowledge.reason.${read.reason}`) }}
      {{ read.explanation }}
    </p>
    <UiButton
      v-if="other && other.page.id !== claim.page.id"
      type="button"
      variant="link"
      class="h-auto self-start p-0 whitespace-normal"
      @click="router.push(pagePath(other.page.id))"
    >
      {{ t('wiki.claim.page', { title: other.page.title }) }}
    </UiButton>
  </div>
</template>
