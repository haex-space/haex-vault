import { toast } from 'vue-sonner'
import type { WikiPage } from '~/lib/wiki/types'
import { WIKI_TABLES } from '~/stores/wiki'

/**
 * The page the tab's path names, read again when it changed anywhere. `undefined` while loading,
 * `null` when there is no such page. `failed` says that the last reading did; a page that was
 * shown before stays.
 */
export function useWikiPage() {
  const { errString } = useErrorString()
  const { locale } = useI18n()
  const router = useTabRouter()
  const store = useWikiStore()

  const id = computed(() => router.route.params.id ?? '')
  const page = shallowRef<WikiPage | null>()
  const failed = ref(false)
  let latest = 0

  /** Reads the page; an answer that a later reading overtook is dropped. */
  async function loadAsync() {
    const wanted = id.value
    if (!wanted) return
    const run = ++latest
    try {
      const read = await store.pageAsync(wanted)
      if (run !== latest) return
      page.value = read
      failed.value = false
    } catch (error) {
      if (run !== latest) return
      failed.value = true
      toast.error(errString(error), { id: 'wiki-page-load-failed' })
    }
  }

  watch(
    id,
    () => {
      page.value = undefined
      failed.value = false
      void loadAsync()
    },
    { immediate: true },
  )
  // The words of claims come in the language they were asked for.
  watch(locale, loadAsync)
  onVaultTablesChanged([...WIKI_TABLES], loadAsync)

  return { id, page, failed, loadAsync }
}
