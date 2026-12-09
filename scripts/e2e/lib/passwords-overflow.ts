// Measuring what sticks out sideways in the password manager (spec 036 FR-042: nothing at 360 px),
// and which elements do.
import type { FlowInstance } from './flows.ts'

/** How far anything in the password manager frame sticks out to the right or scrolls sideways, in
 * pixels (FR-042: nothing at 360 px). Content clipped by an ancestor does not count. */
export async function horizontalOverflow(
  instance: FlowInstance,
  app = '[data-passwords-app]',
): Promise<number> {
  return instance.exec<number>(
    `const frame = document.querySelector(arguments[0]).closest('[data-wm-window-id]')
     const right = frame.getBoundingClientRect().right
     const clipped = (el) => {
       for (let node = el.parentElement; node && node !== frame; node = node.parentElement) {
         if (getComputedStyle(node).overflowX !== 'visible') return true
       }
       return false
     }
     let worst = 0
     for (const el of frame.querySelectorAll('*')) {
       const style = getComputedStyle(el)
       if (style.visibility === 'hidden') continue
       if (style.overflowX === 'auto' || style.overflowX === 'scroll') {
         worst = Math.max(worst, el.scrollWidth - el.clientWidth)
       }
       if (!clipped(el)) worst = Math.max(worst, el.getBoundingClientRect().right - right)
     }
     return worst`,
    [app],
  )
}

/** How far anything inside the element `testId` (a dialog, which may be drawn outside the app's
 * frame) sticks out of it to the right or scrolls sideways, in pixels. */
export async function boxOverflow(
  instance: FlowInstance,
  testId: string,
): Promise<number> {
  return instance.exec<number>(
    `const box = document.querySelector('[data-testid="' + arguments[0] + '"]')
     if (!box) return -1
     const right = box.getBoundingClientRect().right
     let worst = Math.max(0, box.scrollWidth - box.clientWidth)
     for (const el of box.querySelectorAll('*')) {
       const style = getComputedStyle(el)
       if (style.visibility === 'hidden' || style.display === 'none') continue
       if (style.overflowX === 'auto' || style.overflowX === 'scroll') continue
       worst = Math.max(worst, el.getBoundingClientRect().right - right)
     }
     return worst`,
    [testId],
  )
}

/** What sticks out of the frame of `app` (see `horizontalOverflow`), for the message of a failed
 * check: the element, its place in the test ids and by how many pixels. */
export async function overflowCulprits(
  instance: FlowInstance,
  app = '[data-passwords-app]',
): Promise<string[]> {
  return instance.exec<string[]>(
    `const frame = document.querySelector(arguments[0]).closest('[data-wm-window-id]')
     const right = frame.getBoundingClientRect().right
     const clipped = (el) => {
       for (let node = el.parentElement; node && node !== frame; node = node.parentElement) {
         if (getComputedStyle(node).overflowX !== 'visible') return true
       }
       return false
     }
     const out = []
     for (const el of frame.querySelectorAll('*')) {
       const style = getComputedStyle(el)
       if (style.visibility === 'hidden') continue
       const scroll = (style.overflowX === 'auto' || style.overflowX === 'scroll') ? el.scrollWidth - el.clientWidth : 0
       const edge = clipped(el) ? 0 : el.getBoundingClientRect().right - right
       if (scroll > 1 || edge > 1) {
         const id = el.closest('[data-testid]')?.getAttribute('data-testid') ?? ''
         out.push(el.tagName + '.' + String(el.className).slice(0, 80) + ' in [' + id + '] scroll=' + scroll + ' edge=' + Math.round(edge))
       }
     }
     return out.slice(0, 8)`,
    [app],
  )
}
