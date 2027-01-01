/**
 * Which windows outside the password apps show data of the password manager right now (spec 126
 * FR-017). An agent whose profile may not read passwords gets no picture while one does.
 */
import { computed, ref, watch } from 'vue'

/** A drawer is still on the screen while it slides out. */
export const LEAVE_MS = 500

const count = ref(0)

export const passwordDataShown = computed(() => count.value > 0)

/** Counts the calling component in while `isShown` is true, and a moment longer. */
export function useShowsPasswordData(isShown: () => boolean): void {
  watch(
    () => isShown(),
    (shown, _, onCleanup) => {
      if (!shown) return
      count.value++
      // Also runs when the component goes away.
      onCleanup(() => setTimeout(() => count.value--, LEAVE_MS))
    },
    { immediate: true },
  )
}
