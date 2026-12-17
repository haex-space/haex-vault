// The open state of the composer's model picker (spec 120): which rail entry is selected, the search
// query, "Show more" and the favorites. Everything it lists comes from the pure
// `lib/models/pickerOrder.ts`. Shared by both shells (popover and drawer); nothing here is persisted
// except the favorites, which `useModelFavorites` keeps.
import { computed, reactive, ref, type Ref } from 'vue'
import { useModelFavorites } from '~/composables/useModelFavorites'
import {
  effectiveSelection,
  initialSelection,
  pickerView,
  railEntries,
  shortcutTarget,
  type RailSelection,
} from '~/lib/models/pickerOrder'
import type { ModelGroup } from '~/lib/models/types'

export type ModelPickerInput = {
  /** The models the active profile offers. */
  groups: Ref<ModelGroup[]>
  /** The model in use. */
  chosenId: Ref<string>
}

const SEARCH = '[data-testid="chat-model-search"]'
const ROW = '[data-testid="chat-model-row"]'

/** `Ctrl+1` to `Ctrl+5` as the digit 1 to 5, else `null`. */
function shortcutDigit(event: KeyboardEvent): number | null {
  if (!event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
    return null
  }
  return /^[1-5]$/.test(event.key) ? Number(event.key) : null
}

export function useModelPicker(input: ModelPickerInput) {
  const stars = useModelFavorites()

  const railSelection = ref<RailSelection>(
    initialSelection(input.groups.value, input.chosenId.value),
  )
  const query = ref('')
  const expanded = ref(false)
  /** The favorites as they were when the picker opened: a row unstarred since stays in the Favorites view until it closes (FR-015). */
  const openedWith = ref<readonly string[]>(stars.favorites.value)
  /** Favorites toggled during this open session stay available until the next reset. */
  const touchedFavorites = ref<readonly string[]>([])

  /** The rail's selection, or the default one when its provider left the list (a profile change). */
  const selection = computed<RailSelection>(() => {
    const own = railSelection.value
    const gone =
      own.kind === 'provider' &&
      !input.groups.value.some(
        (group) =>
          group.providerId === own.providerId && group.models.length > 0,
      )
    return gone
      ? initialSelection(input.groups.value, input.chosenId.value)
      : own
  })

  const viewFavorites = computed(() => [
    ...openedWith.value,
    ...touchedFavorites.value.filter((id) => !openedWith.value.includes(id)),
    ...stars.favorites.value.filter(
      (id) =>
        !openedWith.value.includes(id) && !touchedFavorites.value.includes(id),
    ),
  ])

  const view = computed(() =>
    pickerView({
      groups: input.groups.value,
      favorites: stars.favorites.value,
      viewFavorites: viewFavorites.value,
      selection: effectiveSelection(selection.value, query.value),
      expanded: expanded.value,
      chosenId: input.chosenId.value,
    }),
  )
  const entries = computed(() => railEntries(input.groups.value))
  /** The stars cannot be changed until the favorites have been read (FR-018). */
  const starsLocked = computed(() => !stars.loaded.value)

  /** Every open starts the same way (FR-005, FR-010): the chosen model's provider, an empty search. */
  function reset() {
    railSelection.value = initialSelection(
      input.groups.value,
      input.chosenId.value,
    )
    query.value = ''
    expanded.value = false
    openedWith.value = stars.favorites.value
    touchedFavorites.value = []
    // A read that failed or never ran is tried again; the stars unlock once it succeeds.
    if (!stars.loaded.value) void stars.loadAsync()
  }

  function setQuery(next: string) {
    query.value = next
  }

  function expand() {
    expanded.value = true
  }

  function select(next: RailSelection) {
    railSelection.value = next
    expanded.value = false
  }

  function toggleFavorite(modelId: string) {
    if (!touchedFavorites.value.includes(modelId)) {
      touchedFavorites.value = [...touchedFavorites.value, modelId]
    }
    void stars.toggleAsync(modelId)
  }

  /**
   * Ctrl+1 to Ctrl+5 while the search is empty: the model of that visible row (research R5). Returns
   * its id, and the caller chooses it and closes the picker; `null` when the key is no shortcut or no
   * row carries it, which leaves the key alone.
   */
  function shortcutPick(event: KeyboardEvent): string | null {
    const digit = shortcutDigit(event)
    if (digit === null || query.value.trim() !== '') return null
    const target = shortcutTarget(view.value.rows, digit)
    if (target !== null) event.preventDefault()
    return target
  }

  /**
   * Arrow keys move focus through the row buttons (the search field above the first), and a typed
   * character on a row, star or rail entry goes to the search field, as the old picker did (spec 031).
   * Enter and Space on a row are the button's own; Ctrl chords are left to `shortcutPick`.
   * `event.currentTarget` is the picker's content.
   */
  function navigate(event: KeyboardEvent) {
    const root = event.currentTarget
    const target = event.target
    if (!(root instanceof HTMLElement) || !(target instanceof HTMLElement)) {
      return
    }
    const search = root.querySelector<HTMLElement>(SEARCH)
    const rows = [...root.querySelectorAll<HTMLElement>(ROW)].filter(
      (row) => !row.matches(':disabled'),
    )
    const own =
      target.closest<HTMLElement>(ROW) ??
      target.parentElement?.querySelector<HTMLElement>(ROW) ??
      null

    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      const down = event.key === 'ArrowDown'
      const index = target === search ? -1 : own ? rows.indexOf(own) : -2
      if (index === -2 || (index === -1 && !down)) return
      const next = index + (down ? 1 : -1)
      const destination = next < 0 ? search : rows[next]
      if (!destination) return
      event.preventDefault()
      destination.focus()
      return
    }

    const typed =
      (event.key.length === 1 && event.key !== ' ') || event.key === 'Backspace'
    if (!typed || event.ctrlKey || event.altKey || event.metaKey) return
    if (target === search || !search) return
    if (own === null && !target.closest('nav')) return
    // The focus moves during the key press, so the key edits the field.
    search.focus()
  }

  return reactive({
    selection,
    query,
    expanded,
    view,
    entries,
    starsLocked,
    reset,
    select,
    setQuery,
    expand,
    navigate,
    toggleFavorite,
    shortcutPick,
  })
}

export type ModelPicker = ReturnType<typeof useModelPicker>
