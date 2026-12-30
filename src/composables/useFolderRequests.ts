import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export type FolderRequest = {
  requestId: string
  frame: string
  extensionId: string
  purpose: { kind: 'read' } | { kind: 'save'; count: number }
  title: string | null
  startPath: string | null
}

/** Module-wide, so a frame can tell whether a dialog is still on screen. */
const queue = ref<FolderRequest[]>([])

export const folderRequestWaiting = () => queue.value.length > 0

/**
 * The folders extensions ask for (spec 131, contracts/folder-request.md): one is shown at a time,
 * the others wait. A request leaves the queue when the host says it ended.
 */
export function useFolderRequests() {
  const offs: UnlistenFn[] = []
  let unmounted = false

  void Promise.all([
    listen<FolderRequest>('extension-folder-request', (event) =>
      queue.value.push(event.payload),
    ),
    listen<{ requestId: string }>('extension-folder-ended', (event) => {
      queue.value = queue.value.filter(
        (r) => r.requestId !== event.payload.requestId,
      )
    }),
  ]).then((listening) => {
    if (unmounted) for (const off of listening) off()
    else offs.push(...listening)
  })
  onScopeDispose(() => {
    unmounted = true
    queue.value = []
    for (const off of offs) off()
  })

  /** `null` cancels. Rejects for a protected folder; the request then stays. */
  async function resolveAsync(
    requestId: string,
    path: string | null,
  ): Promise<void> {
    await invoke('extension_folder_resolve', { requestId, path })
  }

  return { shown: computed(() => queue.value[0]), resolveAsync }
}
