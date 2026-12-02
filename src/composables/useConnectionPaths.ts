import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { ConnectionEntry } from '@bindings/ConnectionEntry'

const CONNECTIONS_CHANGED = 'connections-changed'

/**
 * The open connections to one device and how each reaches it (spec 106, user story 2): read from
 * `connection_paths` and read again whenever `connections-changed` names the device, so what is
 * shown follows a path that moves from a relay to a direct connection. `remoteId` is the other
 * device's endpoint id; with `null` there is nothing to read.
 */
export function useConnectionPaths(remoteId: Ref<string | null>) {
  const entries = ref<ConnectionEntry[]>([])
  const error = ref<unknown>(null)
  let unlisten: UnlistenFn | null = null
  let stopped = false
  let latestRead = 0

  async function readAsync(): Promise<void> {
    const read = ++latestRead
    const wanted = remoteId.value
    if (wanted === null) {
      entries.value = []
      error.value = null
      return
    }
    try {
      const found = await invoke<ConnectionEntry[]>('connection_paths', {
        remoteId: wanted,
      })
      // An answer for a device the prop has left meanwhile is not this one's.
      if (read === latestRead && remoteId.value === wanted) {
        entries.value = found
        error.value = null
      }
    } catch (cause) {
      if (read === latestRead && remoteId.value === wanted) error.value = cause
    }
  }

  onMounted(async () => {
    const stop = await listen<string[]>(CONNECTIONS_CHANGED, (event) => {
      const wanted = remoteId.value
      if (wanted !== null && event.payload.includes(wanted)) void readAsync()
    })
    if (stopped) stop()
    else unlisten = stop
    await readAsync()
  })
  watch(remoteId, (wanted, previous) => {
    if (wanted !== previous) {
      entries.value = []
      error.value = null
    }
    void readAsync()
  })
  onBeforeUnmount(() => {
    stopped = true
    unlisten?.()
  })

  return { entries, error, readAsync }
}
