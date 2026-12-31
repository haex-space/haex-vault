import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { folderRequestWaiting } from '~/composables/useFolderRequests'

export type FrameDialog = {
  requestId: string
  message: string
  title: string | null
  confirmLabel: string | null
  cancelLabel: string | null
  destructive: boolean
}

/**
 * The confirmation one frame asked for (`extension_dialog_confirm`, spec 017 T118): the request
 * of haex-vault's backend, the answer, and its withdrawal. The end of the frame's folder dialog gives the keyboard back as well.
 */
export function useFrameConfirmDialog(
  frame: () => string | null,
  refocus: () => void,
) {
  const dialog = ref<FrameDialog | null>(null)

  /** Answers the open dialog; closing it counts as "cancel". The keyboard goes back to the frame,
   * as after `window.confirm()`, once the frame is no longer inert. */
  function answerDialog(confirmed: boolean): void {
    const open = dialog.value
    dialog.value = null
    if (!open) return
    void invoke('extension_dialog_resolve', {
      requestId: open.requestId,
      confirmed,
    }).catch(() => {})
    refocus()
  }

  function listenDialog(): Promise<UnlistenFn>[] {
    return [
      listen<FrameDialog & { frame: string }>(
        'extension-dialog-request',
        (event) => {
          const request = event.payload
          if (request.frame !== frame()) return
          dialog.value = {
            requestId: request.requestId,
            message: request.message,
            title: request.title,
            confirmLabel: request.confirmLabel,
            cancelLabel: request.cancelLabel,
            destructive: request.destructive,
          }
        },
      ),
      // The question was taken back (its call ended: a cancel, the time limit): remove it.
      listen<{ requestId: string; frame: string }>(
        'extension-dialog-ended',
        (event) => {
          if (event.payload.frame !== frame()) return
          if (dialog.value?.requestId === event.payload.requestId)
            dialog.value = null
        },
      ),
      // The folder dialog of this frame closed (spec 131): the keyboard goes back to it too.
      listen<{ frame: string }>('extension-folder-ended', (event) => {
        if (event.payload.frame !== frame()) return
        // Once the queue has heard of the end too: with another request on screen the keyboard
        // stays with its dialog.
        requestAnimationFrame(() => {
          if (!folderRequestWaiting()) refocus()
        })
      }),
    ]
  }

  return { dialog, answerDialog, listenDialog }
}
