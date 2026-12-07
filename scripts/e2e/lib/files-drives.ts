// What the drive scenarios read and click in the file browser's page (spec 064): the sidebar row of a
// drive, whether a control is gone, a click made inside the page and the text of the toasts.
import type { FlowInstance } from './flows.ts'

/** The test id of the sidebar row labelled `label` (`files-drive-<id>-<label>`), or `null`. */
export const driveRow = (instance: FlowInstance, label: string) =>
  instance.exec<string | null>(
    `const row = [...document.querySelectorAll('[data-testid^="files-drive-"]')]
       .find((el) => el.getAttribute('data-testid').endsWith('-' + arguments[0]))
     return row ? row.getAttribute('data-testid') : null`,
    [label],
  )

export const gone = (instance: FlowInstance, hook: string) =>
  instance.exec<boolean>(
    `return !document.querySelector('[data-testid="' + arguments[0] + '"]')`,
    [hook],
  )

/** Clicks in the page itself: an open dialog of a waiting transfer keeps pointer clicks out. */
export const pageClick = (instance: FlowInstance, hook: string) =>
  instance.exec<boolean>(
    `const el = document.querySelector('[data-testid="' + arguments[0] + '"]')
     if (el) el.click()
     return Boolean(el)`,
    [hook],
  )

export const toastText = (instance: FlowInstance) =>
  instance.exec<string>(
    `return [...document.querySelectorAll('[data-sonner-toast]')]
       .map((el) => el.textContent).join('\\n')`,
  )
