import { invoke } from '@tauri-apps/api/core'
import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import type {
  Wiki,
  WikiDisagreement,
  WikiHits,
  WikiPage,
} from '~/lib/wiki/types'

/** The tables of haex-brain that a page of the wiki is read from, its credibility included. */
export const WIKI_TABLES = [
  'expert',
  'wiki',
  'page*',
  'claim*',
  'quote*',
  'disagreement*',
  'source*',
  'credibility_rating',
  'relies_on',
  'removed_content',
]

/**
 * The wikis of the open vault (spec 133) with their pages, for every window of the app; reloaded
 * when a page was added by the assistant, another window or another device. Pages and searches are
 * read by the view that shows them.
 */
export const useWikiStore = defineStore('wiki', () => {
  const { errString } = useErrorString()
  const { locale } = useI18n()

  const wikis = shallowRef<readonly Wiki[]>([])
  const loaded = ref(false)
  const lastError = ref<string | null>(null)
  const empty = computed(
    () => loaded.value && wikis.value.every((wiki) => wiki.pages.length === 0),
  )

  let latest = 0

  /** Reads the wikis; an answer that a later reading overtook is dropped. */
  async function reloadAsync() {
    const run = ++latest
    // Cleared first, so the same error of a second try is said again.
    lastError.value = null
    try {
      const read = await invoke<Wiki[]>('brain_wiki_contents')
      if (run !== latest) return
      wikis.value = read
      loaded.value = true
    } catch (error) {
      if (run === latest) lastError.value = errString(error)
    }
  }

  onVaultTablesChanged(['expert', 'wiki', 'page'], reloadAsync)

  /** `null` when there is no such page. */
  function pageAsync(id: string) {
    return invoke<WikiPage | null>('brain_wiki_page', {
      id,
      language: locale.value,
    })
  }

  function searchAsync(terms: string) {
    return invoke<WikiHits>('brain_wiki_search', {
      terms,
      language: locale.value,
    })
  }

  /** `null` when there is no such disagreement any more. */
  function disagreementAsync(id: string) {
    return invoke<WikiDisagreement | null>('brain_disagreement_preview', {
      id,
      language: locale.value,
    })
  }

  return {
    wikis,
    loaded,
    empty,
    lastError,
    reloadAsync,
    pageAsync,
    searchAsync,
    disagreementAsync,
  }
})
