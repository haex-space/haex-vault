import { initMessage, readShimMessage } from './shim-protocol.ts'
import type { ShortcutFields } from '../wm/keybindings.ts'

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

  function start(target: Window, shortcuts: readonly ShortcutFields[]): void {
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
          for (const other of attempts) {
            if (other !== port) other.close()
          }
          attempts = [port]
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
