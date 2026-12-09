import type { Ref } from 'vue'
import type { Entry } from '@bindings/Entry'
import type { SourceRef } from '@bindings/SourceRef'
import type {
  DragPayload,
  FilesClipboard,
  PlaceLock,
} from '~/lib/files/clipboard'
import type { PickedFolder } from '~/components/files/FolderPicker.vue'
import type { PinCommand } from '~/lib/files/menus'

/** What a file browser tab hands to `useFilesManage` (spec 044 US3). */
export interface FilesManageOptions {
  source: Ref<SourceRef>
  path: Ref<string | null>
  shown: Ref<Entry[]>
  tabId: string
  reload: () => unknown
  activate: (entry: Entry) => void
  /** The open source is read-only for this vault (a share at level read, spec 056 FR-034). */
  readOnlySource?: Ref<boolean>
  /** Opens the share dialog for an entry of this device or of a storage of the vault (spec 056 US2,
   * T081). */
  share?: (entry: Entry) => void
  /** The tab shows two panels: the menu offers copying and moving into the other one (spec 062). */
  split?: Ref<boolean>
  /** The other panel's folder, `null` without one; what it takes in (spec 062). */
  otherTarget?: () => { lock: PlaceLock } | null
  /** A drop's transfer is through (a drag from the other panel changes its folder, spec 062 FR-014). */
  dropped?: (payload: DragPayload, op: FilesClipboard['op']) => void
  /** Copies or moves entries into the other panel's folder (`useFilesOtherPanel`). */
  toOther?: (op: FilesClipboard['op'], entries: Entry[]) => void
  /** Pinning folders to the sidebar (spec 071): what the menu offers for a folder of the open
   * source, and the change. */
  pins?: {
    offer: (target: string) => PinCommand | undefined
    set: (target: string, on: boolean) => void
  }
  /** Starts a sync rule with this folder or file as its source place (spec 073): the panel opens the
   * sync rule dialog with it. */
  syncRule?: (place: PickedFolder) => void
  /** Hands the selected pass files, PDFs and pictures to Wallet's dialogs (spec 092 US9). */
  wallet?: (entries: Entry[]) => void
}
