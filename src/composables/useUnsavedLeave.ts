import { ref } from 'vue'
import type { CloseGuard, NavigationGuard } from '../lib/wm/types.ts'

/**
 * Asking before an editor's unsaved input is lost (spec 034 edge cases, 051 FR-007b): closing the
 * tab or window goes through the window manager's confirmation, moving the tab elsewhere is held
 * back until the user saves, discards or stays (`PasswordsUnsavedDialog`, shown while
 * `askingToLeave`). With `saveAsync` the close confirmation offers to save or to discard. The
 * editor calls `dispose` when it unmounts.
 */
export function useUnsavedLeave(
  tab: {
    registerCloseGuard(guard: CloseGuard): () => void
    registerNavigationGuard(guard: NavigationGuard): () => void
  },
  options: {
    reasonKey: string
    dirty: () => boolean
    /** Whether a move of the tab keeps the editor and its draft. */
    keepsEditor: (to: {
      path: string
      query: Record<string, string>
    }) => boolean
    /** Input kept outside the editor: closing still asks, also after the editor is gone. */
    heldElsewhere?: () => boolean
    /** Saves from the close confirmation; `false` keeps the tab open. */
    saveAsync?: () => Promise<boolean>
  },
) {
  const askingToLeave = ref(false)
  /** The navigation held back, run once the user has decided. */
  let pending: (() => void) | null = null
  const held = () => options.heldElsewhere?.() ?? false

  const unregisterClose = tab.registerCloseGuard(() => {
    if (!options.dirty() && !held()) return null
    const { reasonKey, saveAsync } = options
    if (!saveAsync) return { reasonKey, confirmAsync: async () => {} }
    let answer: 'save' | 'discard' | null = null
    const choice = (id: 'save' | 'discard') => ({
      id,
      labelKey: `passwords.unsaved.${id}`,
      select: () => {
        answer = id
      },
    })
    return {
      reasonKey,
      choices: [choice('discard'), choice('save')],
      // Another reason's button answers for neither, so the input stays.
      confirmAsync: async () => {
        if (!options.dirty() || answer === 'discard') return true
        return answer === 'save' && (await saveAsync())
      },
    }
  })
  const unregisterNavigation = tab.registerNavigationGuard(
    ({ to, proceed }) => {
      if (!options.dirty() || (to && options.keepsEditor(to))) return false
      pending = proceed
      askingToLeave.value = true
      return true
    },
  )

  function takePending() {
    askingToLeave.value = false
    const proceed = pending
    pending = null
    return proceed
  }

  return {
    askingToLeave,
    async saveAndLeaveAsync(save: () => Promise<boolean>) {
      const proceed = takePending()
      if ((await save()) && proceed) proceed()
    },
    /** `leave` runs when the question did not come from a navigation. */
    discardAndLeave(discard: () => void, leave: () => void) {
      discard()
      const proceed = takePending()
      if (proceed) proceed()
      else leave()
    },
    stay() {
      takePending()
    },
    dispose() {
      if (!held()) unregisterClose()
      unregisterNavigation()
    },
  }
}
