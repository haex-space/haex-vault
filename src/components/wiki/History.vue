<script setup lang="ts">
/**
 * Every version of a page's text (spec 133, US2): who wrote it, when and why, and its text. An
 * earlier one is restored by saving its text as a new version, so nothing is taken back.
 */
import { toast } from 'vue-sonner'
import { pagePath } from '~/lib/wiki/registry'
import type { WikiVersion } from '~/lib/wiki/types'

const { t, d } = useI18n()
const { errString } = useErrorString()
const refusalText = useWikiRefusal()
const versionLabel = useWikiVersionLabel()
const router = useTabRouter()
const store = useWikiStore()
const { id, page, failed, loadAsync } = useWikiPage()

/** `null` until they were read. */
const versions = shallowRef<readonly WikiVersion[] | null>(null)
const versionsFailed = ref(false)
const shown = ref<string | null>(null)
const busy = ref(false)

/** The version that ended a conflict has no note of the user; one saved without a note says `-`. */
function about(version: WikiVersion): string | undefined {
  const reason =
    version.parents.length > 1
      ? t('wiki.history.merged')
      : version.reason === '-'
        ? ''
        : version.reason
  const now = current.value.has(version.id) ? t('wiki.history.current') : ''
  return [now, reason].filter(Boolean).join(' · ') || undefined
}

const current = computed(
  () => new Set((page.value?.heads ?? []).map((head) => head.id)),
)

// The versions of another page never stand here: restoring one would write its text to this page.
watch(id, () => {
  versions.value = null
  versionsFailed.value = false
  shown.value = null
})

// The page is read again after every change; its versions follow. An overtaken answer is dropped.
watch(page, async (loaded) => {
  if (!loaded) return
  try {
    const read = await store.historyAsync(loaded.page.id)
    if (page.value !== loaded) return
    versions.value = read
    versionsFailed.value = false
  } catch (error) {
    if (page.value !== loaded) return
    versionsFailed.value = true
    toast.error(errString(error), { id: 'wiki-history-load-failed' })
  }
})

async function restoreAsync(version: WikiVersion) {
  if (busy.value || version.own_text === null) return
  busy.value = true
  const restored = id.value
  const from = router.route.path
  try {
    const at = d(new Date(version.at), {
      dateStyle: 'medium',
      timeStyle: 'short',
    })
    const answer = await store.saveAsync(
      restored,
      version.own_text,
      t('wiki.history.restored', { at }),
      { kind: 'save', parent: [...current.value][0] ?? null },
    )
    if (answer.refused) toast.error(refusalText(answer.refused))
    else if (router.route.path === from) router.push(pagePath(restored))
  } catch (error) {
    toast.error(errString(error))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <section
    class="mx-auto flex w-full max-w-3xl flex-col gap-4 p-4"
    data-testid="wiki-history"
  >
    <p v-if="page === null" class="text-muted-foreground" role="status">
      {{ t('wiki.page.missing') }}
    </p>
    <WikiLoadFailed
      v-else-if="(!page && failed) || (versionsFailed && !versions)"
      @retry="loadAsync"
    />
    <p v-else-if="!versions" class="text-muted-foreground" role="status">
      {{ t('wiki.loading') }}
    </p>
    <template v-else-if="page">
      <h1 class="text-2xl font-semibold break-words">{{ page.page.title }}</h1>
      <p v-if="page.conflict" class="text-sm text-muted-foreground">
        {{ t('wiki.history.conflict') }}
      </p>
      <WikiTrashNotice v-if="page.page.trashed" :page="page.page.id" />
      <SettingsGroup :label="t('wiki.history.title')">
        <template v-for="version in versions" :key="version.id">
          <SettingsRow
            :title="versionLabel(version)"
            :description="about(version)"
            data-testid="wiki-version-row"
          >
            <UiButton
              type="button"
              variant="outline"
              size="sm"
              :aria-expanded="shown === version.id"
              data-testid="wiki-version-show"
              @click="shown = shown === version.id ? null : version.id"
            >
              {{
                t(
                  shown === version.id
                    ? 'wiki.history.hide'
                    : 'wiki.history.show',
                )
              }}
            </UiButton>
          </SettingsRow>
          <div
            v-if="shown === version.id"
            class="flex flex-col gap-2 p-4"
            data-testid="wiki-version-text"
          >
            <pre class="text-sm break-words whitespace-pre-wrap">{{
              version.own_text ?? t('wiki.page.textRemoved')
            }}</pre>
            <UiButton
              v-if="!current.has(version.id) && version.own_text !== null"
              type="button"
              class="self-end"
              :loading="busy"
              :disabled="page.conflict || page.page.trashed"
              data-testid="wiki-version-restore"
              @click="restoreAsync(version)"
            >
              {{ t('wiki.history.restore') }}
            </UiButton>
          </div>
        </template>
      </SettingsGroup>
    </template>
  </section>
</template>
