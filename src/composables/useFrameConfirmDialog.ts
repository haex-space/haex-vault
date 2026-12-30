import { ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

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
 * of haex-vault's backend, the answer, and its withdrawal.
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
    ]
  }

  return { dialog, answerDialog, listenDialog }
}
