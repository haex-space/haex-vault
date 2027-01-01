<script setup lang="ts">
/**
 * The trash of the wiki (spec 133, FR-011): the pages of every wiki that were moved there, the
 * latest first, each with the way to look at it and to restore it.
 */
import { toast } from 'vue-sonner'
import { pagePath } from '~/lib/wiki/registry'
import type { WikiTrashedPage } from '~/lib/wiki/types'

const { t, d } = useI18n()
const { errString } = useErrorString()
const router = useTabRouter()
const store = useWikiStore()
const { restoring, restoreAsync } = useWikiRestore()

/** `null` until it was read. */
const pages = shallowRef<readonly WikiTrashedPage[] | null>(null)
const failed = ref(false)
let latest = 0

/** Reads the trash; an answer that a later reading overtook is dropped. */
async function loadAsync() {
  const run = ++latest
  try {
    const read = await store.trashAsync()
    if (run !== latest) return
    pages.value = read
    failed.value = false
  } catch (error) {
    if (run !== latest) return
    failed.value = true
    toast.error(errString(error), { id: 'wiki-trash-load-failed' })
  }
}

onMounted(loadAsync)
onVaultTablesChanged(['expert', 'wiki', 'page*'], loadAsync)

const about = ({ wiki, at }: WikiTrashedPage) =>
  [
    wiki,
    t('wiki.trash.since', { at: d(new Date(at), { dateStyle: 'medium' }) }),
  ]
    .filter(Boolean)
    .join(' · ')
</script>

<template>
  <section
    class="mx-auto flex w-full max-w-3xl flex-col gap-4 p-4"
    data-testid="wiki-trash"
  >
    <h1 class="text-2xl font-semibold">{{ t('wiki.trash.title') }}</h1>
    <WikiLoadFailed v-if="failed" @retry="loadAsync" />
    <p v-if="!pages && !failed" class="text-muted-foreground" role="status">
      {{ t('wiki.loading') }}
    </p>
    <p
      v-else-if="pages && !pages.length"
      class="text-muted-foreground"
      data-testid="wiki-trash-empty"
    >
      {{ t('wiki.trash.empty') }}
    </p>
    <SettingsGroup v-else-if="pages" :label="t('wiki.search.pages')">
      <SettingsRow
        v-for="trashed in pages"
        :key="trashed.page.id"
        icon="lucide:file-text"
        :title="trashed.page.title"
        :description="about(trashed)"
        data-testid="wiki-trash-row"
      >
        <UiButton
          type="button"
          variant="ghost"
          size="sm"
          data-testid="wiki-trash-view"
          @click="router.push(pagePath(trashed.page.id))"
        >
          {{ t('wiki.history.show') }}
        </UiButton>
        <UiButton
          type="button"
          variant="outline"
          size="sm"
          :loading="restoring === trashed.page.id"
          :disabled="restoring !== null"
          data-testid="wiki-restore"
          @click="restoreAsync(trashed.page.id)"
        >
          {{ t('wiki.trash.restore') }}
        </UiButton>
      </SettingsRow>
    </SettingsGroup>
  </section>
</template>
