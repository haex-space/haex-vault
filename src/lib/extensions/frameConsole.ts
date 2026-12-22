import { readConsoleForward, type DevConsoleLine } from './devConsole'

/** Forward only console messages from the extension frame that this tab owns. */
export function forwardFrameWindowMessage(
  event: MessageEvent,
  input: {
    frame: HTMLIFrameElement | null
    dev: boolean
    extensionId: string
    onConsoleLine: (line: DevConsoleLine) => void
  },
): void {
  if (!input.frame || event.source !== input.frame.contentWindow) return
  if (input.dev) {
    const line = readConsoleForward(event.data)
    if (line) input.onConsoleLine(line)
    return
  }
  const data = event.data as { type?: unknown } | null
  if (
    data &&
    typeof data.type === 'string' &&
    data.type.startsWith('haexspace:')
  )
    console.debug('[extension]', input.extensionId, data.type)
}
