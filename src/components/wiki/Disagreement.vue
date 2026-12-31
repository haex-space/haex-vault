<script setup lang="ts">
/**
 * The claim an open disagreement sets against `claim` (spec 133, US1): what it says and why the two
 * do not fit, below its own quotes.
 */
import { toast } from 'vue-sonner'
import { pagePath } from '~/lib/wiki/registry'
import type { WikiClaim, WikiDisagreement } from '~/lib/wiki/types'

const props = defineProps<{ claim: WikiClaim; disagreement: string }>()

const { t } = useI18n()
const { errString } = useErrorString()
const statementOf = useShownStatement()
const router = useTabRouter()
const store = useWikiStore()

const read = shallowRef<WikiDisagreement | null>()
const failed = ref(false)
let latest = 0

/** Reads the disagreement; an answer that a later reading overtook is dropped. */
async function loadAsync() {
  const run = ++latest
  try {
    const found = await store.disagreementAsync(props.disagreement)
    if (run !== latest) return
    read.value = found
    failed.value = false
  } catch (error) {
    if (run !== latest) return
    failed.value = true
    // The claim may stand in several places and windows; one toast says it for all.
    toast.error(errString(error), {
      id: `wiki-disagreement-${props.disagreement}`,
    })
  }
}

// The claim is a new object whenever its page or search was read again.
watch(() => props.claim, loadAsync, { immediate: true })

const other = computed(() =>
  read.value?.claims.find(({ id }) => id !== props.claim.id),
)
const statement = computed(() =>
  other.value ? statementOf(other.value.content) : null,
)
</script>

<template>
  <WikiLoadFailed v-if="read === undefined && failed" @retry="loadAsync" />
  <div
    v-else-if="read !== undefined"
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
