import { invoke } from '@tauri-apps/api/core'
import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import type { WikiSave } from '~/lib/wiki/draft'
import type { WikiLabel } from '~/lib/wiki/label'
import type {
  Wiki,
  WikiAnswer,
  WikiDisagreement,
  WikiEdge,
  WikiHits,
  WikiLabels,
  WikiPage,
  WikiPageRef,
  WikiStatement,
  WikiTrashedPage,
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
 * The wikis of the open vault (spec 133) with their pages and labels, for every window of the app; reloaded
 * when a page was added by the assistant, another window or another device. Pages and searches are
 * read by the view that shows them.
 */
export const useWikiStore = defineStore('wiki', () => {
  const { errString } = useErrorString()
  const { locale } = useI18n()

  const wikis = shallowRef<readonly Wiki[]>([])
  const labels = shallowRef<WikiLabels>({ tags: [], properties: [] })
  const loaded = ref(false)
  const lastError = ref<string | null>(null)
  /** Whether the last reading that ended failed; unlike the error it stays during the next one. */
  const failed = ref(false)
  const empty = computed(
    () => loaded.value && wikis.value.every((wiki) => wiki.pages.length === 0),
  )

  let latest = 0

  /**
   * Reads the wikis and labels; an answer that a later reading overtook is dropped. When only the
   * labels cannot be read, the pages are there and the error is said; older labels would not fit them.
   */
  async function reloadAsync() {
    const run = ++latest
    // Cleared first, so the same error of a second try is said again.
    lastError.value = null
    try {
      const [read, used] = await Promise.allSettled([
        invoke<Wiki[]>('brain_wiki_contents'),
        invoke<WikiLabels>('brain_wiki_labels'),
      ])
      if (run !== latest) return
      if (read.status === 'rejected') throw read.reason
      wikis.value = read.value
      loaded.value = true
      if (used.status === 'rejected') {
        labels.value = { tags: [], properties: [] }
        throw used.reason
      }
      labels.value = used.value
      failed.value = false
    } catch (error) {
      if (run !== latest) return
      lastError.value = errString(error)
      failed.value = true
    }
  }

  onVaultTablesChanged(['expert', 'wiki', 'page*'], reloadAsync)

  /** `null` when there is no such page. */
  function pageAsync(id: string) {
    return invoke<WikiPage | null>('brain_wiki_page', {
      id,
      language: locale.value,
    })
  }

  /** The pages and claims with all words of `terms`, of the pages that carry `label` if given. */
  function searchAsync(terms: string, label: WikiLabel | null) {
    return invoke<WikiHits>('brain_wiki_search', {
      wanted: {
        terms,
        tag: label?.kind === 'tag' ? label.tag : null,
        property: label?.kind === 'property' ? [label.key, label.value] : null,
      },
      language: locale.value,
    })
  }

  /** The links between the pages of a wiki. */
  function graphAsync(id: string) {
    return invoke<WikiEdge[]>('brain_wiki_graph', { id })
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

  /** Gives a page another title; links with the one it had keep leading to it. */
  function renamePageAsync(id: string, title: string) {
    return invoke<WikiAnswer<{ page: WikiPageRef }>>('brain_wiki_rename_page', {
      id,
      title,
    })
  }

  /** Moves a page to the trash, or takes it out of it. */
  function setTrashedAsync(id: string, trashed: boolean) {
    return invoke<WikiPageRef>('brain_wiki_set_trashed', { id, trashed })
  }

  /** The pages in the trash of every wiki, the latest first. */
  function trashAsync() {
    return invoke<WikiTrashedPage[]>('brain_wiki_trash')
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
    labels,
    loaded,
    empty,
    lastError,
    failed,
    reloadAsync,
    pageAsync,
    searchAsync,
    graphAsync,
    disagreementAsync,
    historyAsync,
    addPageAsync,
    renamePageAsync,
    setTrashedAsync,
    trashAsync,
    saveAsync,
    proposeAsync,
  }
})
