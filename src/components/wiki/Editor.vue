<script setup lang="ts">
/**
 * The text of a page as Markdown (spec 133, US2). One save stores one version; what is typed stays
 * a draft until then, also when the editor is left. A refused text stays in the field with the
 * reason. In a conflict the other versions stand below, and saving ends it.
 */
import { toast } from 'vue-sonner'
import { openMarkdownLink } from '~/composables/useMarkdownLinks'
import { renderMarkdown } from '~/lib/markdown/render'
import {
  insertAt,
  isDirty,
  isOutdated,
  otherVersions,
  saveOf,
} from '~/lib/wiki/draft'
import { pagePath } from '~/lib/wiki/registry'
import { wikiMarkdown, withoutProperties } from '~/lib/wiki/text'

const { t } = useI18n()
const { errString } = useErrorString()
const refusalText = useWikiRefusal()
const fieldLabels = useFieldLabels()
const versionLabel = useWikiVersionLabel()
const router = useTabRouter()
const store = useWikiStore()
const drafts = useWikiDraftsStore()
const { id, page, failed, loadAsync } = useWikiPage()

const root = useTemplateRef<HTMLElement>('root')
const preview = ref(false)
const busy = computed(() => drafts.saving.has(id.value))
const error = ref('')
let left = false
onUnmounted(() => (left = true))

const draft = computed(() => drafts.of(id.value))
const heads = computed(() => page.value?.heads ?? [])
/** The page changed since this draft was started; it cannot end the conflict it does not know. */
const outdated = computed(
  () => draft.value !== null && isOutdated(draft.value, heads.value),
)
const merging = computed(
  () =>
    draft.value !== null && saveOf(draft.value, heads.value).kind === 'merge',
)
const others = computed(() =>
  draft.value ? otherVersions(draft.value, heads.value) : [],
)
const notice = computed(() => {
  if (outdated.value && !draft.value?.parents.length) return 'firstText'
  if (outdated.value) return 'outdated'
  return merging.value ? 'merging' : null
})
const changed = computed(
  () => draft.value !== null && (isDirty(draft.value) || merging.value),
)
/** A page in the trash keeps its draft and takes no version. */
const canSave = computed(() => changed.value && !page.value?.page.trashed)

// Also when another window on this page saved or discarded the draft they share, and after a save,
// which holds the draft back. `page` is read by a getter: a shallow ref in the list makes Vue call
// back on every run, also for the draft this sets.
watch(
  [() => page.value, () => draft.value === null, busy],
  ([shown]) => {
    if (shown) drafts.open(shown.page.id, shown.heads)
  },
  { immediate: true },
)
watch(
  () => draft.value?.text,
  () => (error.value = ''),
)
watch(id, () => {
  preview.value = false
  error.value = ''
})

const rendered = computed(() =>
  preview.value
    ? renderMarkdown(withoutProperties(draft.value?.text ?? ''), wikiMarkdown())
    : '',
)

/** Puts the mark of a claim where the cursor is. */
async function insertClaim(claim: string) {
  if (!draft.value) return
  preview.value = false
  await nextTick()
  const field = root.value?.querySelector('textarea')
  const end = draft.value.text.length
  const placed = insertAt(
    draft.value.text,
    `{{claim:${claim}}}`,
    field?.selectionStart ?? end,
    field?.selectionEnd ?? end,
  )
  draft.value.text = placed.text
  await nextTick()
  field?.focus()
  field?.setSelectionRange(placed.cursor, placed.cursor)
}

async function saveAsync() {
  const written = draft.value
  const saved = id.value
  const from = router.route.path
  if (!written || !canSave.value || busy.value) return
  drafts.saving.add(saved)
  const { text, reason } = written
  try {
    const answer = await store.saveAsync(
      saved,
      text,
      reason.trim(),
      saveOf(written, heads.value),
    )
    if (answer.refused) {
      const said = refusalText(answer.refused)
      if (!left && router.route.path === from && written.text === text) {
        // It is said at the field, which still shows the refused text.
        preview.value = false
        error.value = said
      } else {
        toast.error(said)
      }
      return
    }
    if (written.text !== text) {
      // Typed on while it was saved: that text goes on from the version just stored.
      written.base = text
      written.parents = [answer.version.id]
      // The note was about the version just stored.
      if (written.reason === reason) written.reason = ''
      return
    }
    drafts.discard(saved)
    // Not when the user went on to another place meanwhile, such as the history of the page.
    if (router.route.path === from) router.replace(pagePath(saved))
  } catch (cause) {
    toast.error(errString(cause))
  } finally {
    drafts.saving.delete(saved)
  }
}

function discard() {
  if (busy.value) return
  drafts.discard(id.value)
  router.replace(pagePath(id.value))
}
</script>

<template>
  <div
    ref="root"
    class="mx-auto flex w-full max-w-3xl flex-col gap-4 p-4"
    data-testid="wiki-editor"
  >
    <p v-if="page === null" class="text-muted-foreground" role="status">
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
    <template v-else-if="page && draft">
      <h1 class="text-2xl font-semibold break-words">{{ page.page.title }}</h1>
      <WikiTrashNotice v-if="page.page.trashed" :page="page.page.id" />
      <p
        v-if="notice"
        class="flex items-start gap-2 rounded-xl bg-muted p-4 text-sm"
        role="status"
        data-testid="wiki-editor-notice"
      >
        <Icon name="lucide:triangle-alert" class="mt-0.5 size-4 shrink-0" />
        {{ t(`wiki.editor.${notice}`) }}
      </p>

      <!-- eslint-disable vue/no-v-html -->
      <div
        v-if="preview"
        class="chat-markdown rounded-xl bg-muted p-4"
        data-testid="wiki-preview"
        @click="openMarkdownLink"
        v-html="rendered"
      />
      <!-- eslint-enable vue/no-v-html -->
      <UiTextarea
        v-else
        id="wiki-editor-text"
        v-model="draft.text"
        class="[&_textarea]:min-h-80"
        :label="t('wiki.editor.text')"
        :error="error"
        data-testid="wiki-editor-text"
        @keydown.ctrl.s.prevent="saveAsync"
        @keydown.meta.s.prevent="saveAsync"
      />
      <p class="text-xs text-muted-foreground">{{ t('wiki.editor.hint') }}</p>
      <UiInput
        v-if="!merging"
        id="wiki-editor-reason"
        v-model="draft.reason"
        type="text"
        :label="t('wiki.editor.reason')"
        :labels="fieldLabels.input.value"
        data-testid="wiki-editor-reason"
      />

      <div class="flex flex-wrap justify-end gap-2">
        <UiButton
          type="button"
          variant="outline"
          data-testid="wiki-editor-preview"
          @click="preview = !preview"
        >
          {{ t(preview ? 'wiki.editor.write' : 'wiki.editor.preview') }}
        </UiButton>
        <UiButton
          type="button"
          variant="outline"
          :disabled="busy"
          data-testid="wiki-editor-discard"
          @click="discard"
        >
          {{ t(changed ? 'wiki.editor.discard' : 'wiki.cancel') }}
        </UiButton>
        <UiButton
          type="button"
          :loading="busy"
          :disabled="!canSave"
          data-testid="wiki-editor-save"
          @click="saveAsync"
        >
          {{ t('wiki.editor.save') }}
        </UiButton>
      </div>

      <section
        v-for="head in others"
        :key="head.id"
        class="flex flex-col gap-2"
        data-testid="wiki-other-version"
      >
        <h2 class="text-sm font-semibold">{{ versionLabel(head) }}</h2>
        <pre
          class="rounded-xl bg-muted p-4 text-sm break-words whitespace-pre-wrap"
          >{{ head.own_text ?? t('wiki.page.textRemoved') }}</pre>
      </section>

      <section v-if="page.claims.length" class="flex flex-col gap-2">
        <h2 class="px-1 text-sm font-semibold">
          {{ t('wiki.editor.claims') }}
        </h2>
        <div
          v-for="claim in page.claims"
          :key="claim.id"
          class="flex flex-col gap-1"
        >
          <WikiClaimCard :claim="claim" />
          <UiButton
            type="button"
            variant="outline"
            size="sm"
            class="self-end"
            data-testid="wiki-editor-claim"
            @click="insertClaim(claim.id)"
          >
            {{ t('wiki.editor.insertClaim') }}
          </UiButton>
        </div>
      </section>
    </template>
  </div>
</template>
