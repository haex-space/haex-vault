import { initMessage, readShimMessage } from './shim-protocol.ts'
import type { ShortcutFields } from '../wm/keybindings.ts'

/** The frame's window, as far as the init needs it (the script tests have no DOM types). */
interface InitTarget {
  postMessage(
    message: unknown,
    targetOrigin: string,
    transfer: MessagePort[],
  ): void
}

/** Retries the host-to-frame shim init until a document answers on its channel. */
export function createFrameShimChannel(
  intervalMs: number,
  onMessage: (data: unknown) => void,
) {
  let active: MessagePort | null = null
  let attempts: MessagePort[] = []
  let timer: ReturnType<typeof setInterval> | null = null

  function close(): void {
    if (timer) clearInterval(timer)
    timer = null
    for (const port of attempts) port.close()
    attempts = []
    active?.close()
    active = null
  }

  function start(
    target: InitTarget,
    shortcuts: readonly ShortcutFields[],
  ): void {
    close()
    const sendInit = () => {
      const channel = new MessageChannel()
      const port = channel.port1
      attempts.push(port)
      port.onmessage = (event: MessageEvent) => {
        if (!attempts.includes(port)) return
        const effect = readShimMessage(event.data, shortcuts)
        if (effect?.kind === 'hello') {
          if (timer) clearInterval(timer)
          timer = null
          active = port
          // A document that answers late takes the queued inits one after the other and keeps the
          // last port: the older ones are dead, a newer one may still answer.
          const answered = attempts.indexOf(port)
          for (const older of attempts.slice(0, answered)) older.close()
          attempts = attempts.slice(answered)
        }
        onMessage(event.data)
      }
      try {
        target.postMessage(initMessage(shortcuts), '*', [channel.port2])
      } catch {
        port.close()
        attempts = attempts.filter((attempt) => attempt !== port)
      }
    }
    sendInit()
    timer = setInterval(sendInit, intervalMs)
  }

  function post(message: unknown): void {
    active?.postMessage(message)
  }

  return { start, close, post }
}
