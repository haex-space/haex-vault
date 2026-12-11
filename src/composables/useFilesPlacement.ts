import { toast } from 'vue-sonner'
import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import type { TransferOp } from '@bindings/TransferOp'
import {
  dropOp,
  EMPTY_SELECTION,
  pasteRefusal,
  sameSource,
  type DragPayload,
  type FilesClipboard,
  type PlaceLock,
  type Selection,
} from '~/lib/files/clipboard'
import type { FilesManageOptions } from '~/lib/files/manageOptions'
import type { useFilesTransfersStore } from '~/stores/filesTransfers'

export interface FilesPlacementDeps {
  options: Pick<FilesManageOptions, 'readOnlySource' | 'dropped'>
  source: Ref<SourceRef>
  path: Ref<string | null>
  tabId: string
  reload: () => unknown
  transfers: ReturnType<typeof useFilesTransfersStore>
  selection: Ref<Selection>
  folderOwned: Readonly<Ref<boolean>>
  entryAt: (target: string) => Entry | undefined
  t: (key: string) => string
  errorText: (cause: unknown) => string
}

/**
 * The transfers a file browser tab starts from the clipboard, a drop inside haex-vault and a drop
 * from the system (spec 044 US3, spec 062), moved out of `useFilesManage`: starting one, refusing
 * a paste, and where a drop goes.
 */
export function useFilesPlacement(deps: FilesPlacementDeps) {
  const {
    options,
    source,
    path,
    tabId,
    reload,
    transfers,
    selection,
    folderOwned,
    entryAt,
    t,
    errorText,
  } = deps

  /** Starts a transfer; a refusal shows as a message. Whether it started. */
  async function startAsync(
    op: TransferOp,
    from: SourceRef,
    paths: string[],
    to: string | null,
    onDone?: () => void,
    targetSource: SourceRef = source.value,
  ): Promise<boolean> {
    try {
      await transfers.startAsync(
        op,
        from,
        paths,
        to === null ? null : { source: targetSource, path: to },
        tabId,
        // A storage is not watched: its folder loads again once the transfer is through.
        () => {
          void reload()
          onDone?.()
        },
      )
      return true
    } catch (cause) {
      toast.error(errorText(cause))
      return false
    }
  }

  /**
   * Copies or moves `clip` into the folder `target` of `targetSource` (paste, a drop inside haex-vault,
   * or the other panel's folder, spec 062). Whether the transfer started; `onDone` runs when it is
   * through.
   */
  async function placeAsync(
    clip: FilesClipboard,
    target: string,
    targetLock: PlaceLock,
    targetSource: SourceRef = source.value,
    onDone?: () => void,
  ): Promise<boolean> {
    const refusal = pasteRefusal(
      clip.op,
      clip.folder,
      clip.items,
      { path: target, ...targetLock },
      sameSource(clip.source, targetSource),
    )
    if (refusal === 'nothing') return false
    if (refusal) {
      toast.error(t(`files.error.${refusal}`))
      return false
    }
    return await startAsync(
      clip.op === 'cut' ? 'move' : 'copy',
      clip.source as SourceRef,
      clip.items.map((item) => item.path),
      target,
      onDone,
      targetSource,
    )
  }

  function onDrop(
    payload: DragPayload,
    target: string,
    keys: { ctrl: boolean; alt: boolean },
  ) {
    // Dropped onto itself.
    if (payload.items.some((item) => item.path === target)) return
    const op = dropOp(sameSource(payload.source, source.value), {
      ...keys,
      mac: /Mac/.test(navigator.userAgent),
    })
    const lock: PlaceLock = {
      haexOwned:
        target === path.value
          ? folderOwned.value
          : (entryAt(target)?.haexOwned ?? false),
      readOnly: options.readOnlySource?.value ?? false,
    }
    selection.value = EMPTY_SELECTION
    void placeAsync({ ...payload, op }, target, lock, undefined, () =>
      options.dropped?.(payload, op),
    )
  }

  async function importDropped(paths: string[]) {
    if (!path.value) return
    try {
      await transfers.importAsync(
        paths,
        { source: source.value, path: path.value },
        tabId,
      )
    } catch (cause) {
      toast.error(errorText(cause))
    }
  }

  return { startAsync, placeAsync, onDrop, importDropped }
}
