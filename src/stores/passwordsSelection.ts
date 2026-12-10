import { computed, reactive } from 'vue'
import { defineStore } from 'pinia'
import { useWmTab } from '~/composables/useWmTab'
import {
  emptySelection,
  pruneSelection,
  selectAll,
  selectRange,
  toggle,
  type SelectionState,
} from '~/lib/passwords/selection'

/**
 * The entries the user selected in the list (spec 034, US2, FR-012): the logic is the pure module
 * `lib/passwords/selection.ts`, this store only holds the state for the list, the toolbar and the
 * sidebar drop targets. Selecting is local to the window and never persisted: one selection per tab
 * (the app runs in several windows at once), gone when it is cleared (the list clears it when it
 * goes away).
 */
export const usePasswordsSelectionStore = defineStore(
  'passwordsSelection',
  () => {
    const byTab = reactive(new Map<string, SelectionState>())

    /** The selection of one tab. */
    function forTab(tabId: string) {
      const state = computed({
        get: () => byTab.get(tabId) ?? emptySelection(),
        set: (value) => {
          byTab.set(tabId, value)
        },
      })

      const ids = computed(() => state.value.selected)
      const count = computed(() => state.value.selected.length)
      const active = computed(() => count.value > 0)
      // Every row asks on each render of the list; a set keeps that linear in the rows.
      const selectedSet = computed(() => new Set(state.value.selected))

      function isIdSelected(id: string): boolean {
        return selectedSet.value.has(id)
      }
      function toggleId(id: string) {
        state.value = toggle(state.value, id)
      }
      function rangeTo(visible: readonly string[], id: string) {
        state.value = selectRange(state.value, visible, id)
      }
      function selectEvery(visible: readonly string[]) {
        state.value = selectAll(visible)
      }
      function clear() {
        byTab.delete(tabId)
      }
      /** Forgets what no longer exists or no longer shows. */
      function keepOnly(existing: ReadonlySet<string>) {
        state.value = pruneSelection(state.value, existing)
      }

      return reactive({
        ids,
        count,
        active,
        isIdSelected,
        toggleId,
        rangeTo,
        selectEvery,
        clear,
        keepOnly,
      })
    }

    return { forTab }
  },
)

/** The selection of the tab the calling component runs in. */
export function usePasswordsSelection() {
  return usePasswordsSelectionStore().forTab(useWmTab().tabId)
}
