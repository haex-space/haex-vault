import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import type { FolderKeys } from '~/composables/useFilesKeyboard'
import type { FilesView } from '~/composables/useFilesPrefs'
import type { FilesPanelContext } from '~/composables/useFilesSplit'
import type { PlaceLock, Selection } from '~/lib/files/clipboard'
import { shownNameKey } from '~/lib/files/encrypted'
import type { FilesCommand } from '~/lib/files/menus'
import type { SplitSide } from '~/lib/files/split'

/**
 * Where the keyboard and the focus of one file browser panel go (spec 044 FR-017b, spec 062): the
 * panel's root and its folder view, the keys (`useFilesKeyboard`), the panel's handle in the frame,
 * and the focus that returns to the row or the empty area a sync rule dialog was opened from.
 */
export function useFilesPanelFocus(options: {
  side: SplitSide
  context: FilesPanelContext
  source: Readonly<Ref<SourceRef>>
  path: Readonly<Ref<string | null>>
  shown: Ref<Entry[]>
  selection: Ref<Selection>
  view: Readonly<Ref<FilesView>>
  runKey: (command: FilesCommand, targets: Selection | null) => boolean
  clearSelection: () => void
  folderLock: Readonly<Ref<PlaceLock>>
  goUp: () => void
  reload: () => unknown
  /** The sync rule dialog of the panel and the path of the row it was opened from. */
  syncRuleOpen: Readonly<Ref<boolean>>
  syncRuleFocusPath: Readonly<Ref<string | null>>
}) {
  const { t } = useI18n()
  const { context, source, path, shown, selection } = options
  const prefs = useFilesPrefs()

  const root = useTemplateRef<HTMLElement>('root')
  const folderView = useTemplateRef<FolderKeys>('folderView')

  // --- Keyboard (FR-017b) ---

  const { onKeydown } = useFilesKeyboard({
    root,
    folderView,
    shown,
    selection,
    grid: computed(() => options.view.value === 'grid'),
    nameOf: (entry) => {
      const key = shownNameKey(entry)
      return key ? t(key) : entry.name
    },
    runKey: options.runKey,
    clearSelection: options.clearSelection,
    split: context.split,
    switchPanel: context.switchPanel,
    up: options.goUp,
    reload: () => void options.reload(),
    toggleHidden: () => prefs.setShowHidden(!prefs.showHidden.value),
  })

  /** The last entry the keyboard or the pointer reached, else the first. */
  function focus() {
    // The anchor may be an entry of a folder this panel has left: then the first entry, or the empty
    // list itself, takes the focus.
    const anchor = selection.value.anchor
    const entry =
      shown.value.find((candidate) => candidate.path === anchor)?.path ??
      shown.value[0]?.path
    if (entry) void folderView.value?.focusEntry(entry)
    else folderView.value?.focus()
  }

  /**
   * Waits until the closed dialog is gone from the page. Reka puts the focus back where it was when
   * the dialog opened only after the dialog's leave animation, in a timeout of its own, so a focus
   * set earlier is taken away again (the empty area's menu left the focus on the row of the step
   * before). The wait is bounded: another dialog that stays open must not hold it forever.
   */
  async function dialogGone() {
    await nextTick()
    for (let waited = 0; waited < 1500; waited += 25) {
      if (!document.querySelector('[role="dialog"], [role="alertdialog"]'))
        break
      await new Promise((resolve) => setTimeout(resolve, 25))
    }
    await new Promise((resolve) => setTimeout(resolve, 0))
  }

  // Return to the menu's row (which need not be the selection anchor), or its empty area.
  watch(options.syncRuleOpen, async (isOpen) => {
    if (isOpen) return
    await dialogGone()
    if (options.syncRuleOpen.value) return
    if (
      options.syncRuleFocusPath.value &&
      shown.value.some(
        (entry) => entry.path === options.syncRuleFocusPath.value,
      )
    )
      void folderView.value?.focusEntry(options.syncRuleFocusPath.value)
    else folderView.value?.focus()
  })

  const unregister = context.register({
    side: options.side,
    target: () => ({
      source: source.value,
      path: path.value,
      lock: options.folderLock.value,
    }),
    reload: () => options.reload(),
    clearSelection: () => options.clearSelection(),
    focus,
    keydown: onKeydown,
  })
  onBeforeUnmount(unregister)

  return { root, folderView, onKeydown }
}
