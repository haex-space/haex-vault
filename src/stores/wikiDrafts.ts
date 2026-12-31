import { defineStore } from 'pinia'
import { reactive } from 'vue'
import {
  isDirty,
  refreshDraft,
  startDraft,
  type WikiDraft,
} from '~/lib/wiki/draft'
import type { WikiHead } from '~/lib/wiki/types'

/**
 * The unsaved texts of wiki pages by page (spec 133, FR-005). They outlive the editor, its tab and
 * its window, and two windows on the same page write one draft. They end with the vault's session.
 */
export const useWikiDraftsStore = defineStore('wikiDrafts', () => {
  const drafts = reactive(new Map<string, WikiDraft>())

  /** The draft of the page; while its text has no change, it follows what the page says now. */
  function open(page: string, heads: readonly WikiHead[]): WikiDraft {
    const kept = drafts.get(page)
    drafts.set(page, kept ? refreshDraft(kept, heads) : startDraft(heads))
    return drafts.get(page)!
  }

  const of = (page: string): WikiDraft | null => drafts.get(page) ?? null

  const unsaved = (page: string): boolean => {
    const draft = drafts.get(page)
    return draft !== undefined && isDirty(draft)
  }

  const discard = (page: string) => drafts.delete(page)

  return { open, of, unsaved, discard }
})
