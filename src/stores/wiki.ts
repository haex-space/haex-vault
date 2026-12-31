import { invoke } from '@tauri-apps/api/core'
import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import type { WikiSave } from '~/lib/wiki/draft'
import type {
  Wiki,
  WikiAnswer,
  WikiDisagreement,
  WikiHits,
  WikiPage,
  WikiPageRef,
  WikiStatement,
  WikiVersion,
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

  /** Every version of a page's text, newest first. */
  async function historyAsync(id: string) {
    const found = await invoke<{ versions: WikiVersion[] }>(
      'brain_wiki_history',
      { id },
    )
    return found.versions.reverse()
  }

  /** Adds a page; a wiki that does not exist yet is created with it. */
  function addPageAsync(wiki: string, title: string) {
    return invoke<WikiAnswer<{ page: WikiPageRef }>>('brain_wiki_add_page', {
      wiki,
      title,
    })
  }

  function saveAsync(id: string, text: string, reason: string, how: WikiSave) {
    type Answer = WikiAnswer<{ version: WikiVersion }>
    return how.kind === 'merge'
      ? invoke<Answer>('brain_wiki_merge', { id, text, heads: how.heads })
      : invoke<Answer>('brain_wiki_save', {
          id,
          text,
          reason,
          parent: how.parent,
        })
  }

  function proposeAsync(statement: WikiStatement) {
    /**
     * `page` holds the claim: another one when the same statement stands there already, `null` when
     * the claim was stored but could not be read back.
     */
    type Proposed = {
      claim: string
      page: WikiPageRef | null
      disagreements: number
    }
    return invoke<WikiAnswer<Proposed>>('brain_wiki_propose', { statement })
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
    historyAsync,
    addPageAsync,
    saveAsync,
    proposeAsync,
  }
})
