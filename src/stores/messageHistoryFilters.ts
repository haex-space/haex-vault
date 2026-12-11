import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import type { MessageHistoryKind } from '@bindings/MessageHistoryKind'
import type { MessageHistorySource } from '@bindings/MessageHistorySource'

/**
 * The filters of "Meldungen" (spec 117 US3): kinds and sources, none chosen meaning all, and a
 * search text. Kept here so they survive leaving the page in the same session (US3 scenario 4);
 * not stored and not synced.
 */
export const useMessageHistoryFiltersStore = defineStore(
  'messageHistoryFilters',
  () => {
    const kinds = ref<MessageHistoryKind[]>([])
    const sources = ref<MessageHistorySource[]>([])
    const text = ref('')
    const resetVersion = ref(0)
    const active = computed(
      () =>
        kinds.value.length > 0 ||
        sources.value.length > 0 ||
        text.value.trim() !== '',
    )
    function reset() {
      kinds.value = []
      sources.value = []
      text.value = ''
      resetVersion.value += 1
    }
    return { kinds, sources, text, resetVersion, active, reset }
  },
)
