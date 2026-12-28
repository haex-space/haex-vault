import { refAutoReset } from '@vueuse/core'
import { watch } from 'vue'

export const SWAP_DELAY_MS = 600

/**
 * `true` for a moment after a prompt's `id` changes from one question to another, so a click aimed
 * at the question that just went away does not answer the one that took its place.
 */
export function useSwapDelay(id: () => string | undefined) {
  const swapping = refAutoReset(false, SWAP_DELAY_MS)
  watch(id, (next, previous) => {
    if (next !== undefined && previous !== undefined) swapping.value = true
  })
  return swapping
}
