import { toast } from 'vue-sonner'
import type { WikiPage } from '~/lib/wiki/types'
import { WIKI_TABLES } from '~/stores/wiki'

/**
 * The page the tab's path names, read again when it changed anywhere. `undefined` while loading,
 * `null` when there is no such page.
 */
export function useWikiPage() {
  const { errString } = useErrorString()
  const router = useTabRouter()
  const store = useWikiStore()

  const id = computed(() => router.route.params.id ?? '')
  const page = shallowRef<WikiPage | null>()
  let latest = 0

  async function loadAsync() {
    const wanted = id.value
    if (!wanted) return
    const run = ++latest
    try {
      const read = await store.pageAsync(wanted)
      if (run === latest) page.value = read
    } catch (error) {
      if (run === latest) toast.error(errString(error))
    }
  }

  watch(
    id,
    () => {
      page.value = undefined
      void loadAsync()
    },
    { immediate: true },
  )
  onVaultTablesChanged([...WIKI_TABLES], loadAsync)

  return { id, page, loadAsync }
}
