/**
 * The questions of one kind that wait for the user, the oldest first. A question ends with whoever
 * asks, not after a time (spec 126 FR-032): Rust tells with `consent-question-closed` that nobody
 * waits for it any more, or that it was answered elsewhere, and it leaves the queue.
 */
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

/** How long the dialog stays away after its question ended by itself. */
const PAUSE_MS = 600

/** Whether each queue on the screen hears its questions. */
const queues = new Set<Promise<boolean>>()

/** Resolves with whether every question can reach the user, once all queues listen or failed to. */
export async function consentQueuesReadyAsync() {
  return (await Promise.all(queues)).every((listening) => listening)
}

export function useConsentQueue<T extends { requestId: string }>(
  event: string,
  onRequest?: (request: T) => void,
) {
  const queue = shallowRef<T[]>([])
  // The next question must not slip under a click that was meant for the one that just ended.
  const paused = shallowRef(false)
  const current = computed(() => (paused.value ? undefined : queue.value[0]))
  let pause: ReturnType<typeof setTimeout> | undefined
  const unlisten: UnlistenFn[] = []
  let unmounted = false

  function remove(requestId: string) {
    queue.value = queue.value.filter(
      (request) => request.requestId !== requestId,
    )
  }

  function onClosed(requestId: string) {
    if (current.value?.requestId === requestId) {
      paused.value = true
      pause = setTimeout(() => (paused.value = false), PAUSE_MS)
    }
    remove(requestId)
  }

  async function keepAsync(listening: Promise<UnlistenFn>) {
    const stop = await listening
    if (unmounted) stop()
    else unlisten.push(stop)
  }

  async function listenAsync(listening: () => Promise<UnlistenFn>) {
    try {
      await keepAsync(listening())
      return true
    } catch (error) {
      console.error(`[consent] listening for ${event} failed`, error)
      return false
    }
  }

  /** Resolves with whether the queue hears questions, once it does or could not start to. */
  const ready = (async () => {
    // First, so that no question comes in whose end is missed. Without it a question stays until it
    // is answered, which is better than not hearing it at all.
    await listenAsync(() =>
      listen<string>('consent-question-closed', (closed) =>
        onClosed(closed.payload),
      ),
    )
    return await listenAsync(() =>
      listen<T>(event, ({ payload }) => {
        queue.value = [...queue.value, payload]
        onRequest?.(payload)
      }),
    )
  })()

  queues.add(ready)

  onBeforeUnmount(() => {
    unmounted = true
    queues.delete(ready)
    clearTimeout(pause)
    for (const stop of unlisten) stop()
  })

  return { current, remove }
}
