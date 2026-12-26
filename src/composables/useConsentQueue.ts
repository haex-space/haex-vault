/**
 * The questions of one kind that wait for the user, the oldest first. A question ends with whoever
 * asks, not after a time (spec 126 FR-032): Rust tells with `consent-question-closed` that nobody
 * waits for it any more, or that it was answered elsewhere, and it leaves the queue.
 */
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

export function useConsentQueue<T extends { requestId: string }>(
  event: string,
  onRequest?: (request: T) => void,
) {
  const queue = shallowRef<T[]>([])
  const current = computed(() => queue.value[0])
  const unlisten: UnlistenFn[] = []
  let unmounted = false

  function remove(requestId: string) {
    queue.value = queue.value.filter(
      (request) => request.requestId !== requestId,
    )
  }

  async function keepAsync(listening: Promise<UnlistenFn>) {
    const stop = await listening
    if (unmounted) stop()
    else unlisten.push(stop)
  }

  /** Resolves when the queue hears questions, or could not start to. */
  const ready = (async () => {
    try {
      // First, so that no question comes in whose end is missed.
      await keepAsync(
        listen<string>('consent-question-closed', (closed) =>
          remove(closed.payload),
        ),
      )
      await keepAsync(
        listen<T>(event, ({ payload }) => {
          queue.value = [...queue.value, payload]
          onRequest?.(payload)
        }),
      )
    } catch (error) {
      console.error(`[consent] listening for ${event} failed`, error)
    }
  })()

  onBeforeUnmount(() => {
    unmounted = true
    for (const stop of unlisten) stop()
  })

  return { current, remove, ready }
}
