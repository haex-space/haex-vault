// The tabs of an open password entry (spec 036): which one is active, tapping one and waiting for its
// slide to rest, and the editor round trip through the tab Extra.
import type { FlowInstance } from './flows.ts'
import type { WaitContext } from './sync-flows.ts'

/** The tab of an open entry (spec 036) as the tab bar marks it, or `null` when no tab bar shows. */
export async function activeTab(
  instance: FlowInstance,
): Promise<string | null> {
  return instance.exec<string | null>(
    `const on = document.querySelector('[data-testid^="entry-tab-"][data-state="active"]')
     return on ? on.getAttribute('data-testid').slice('entry-tab-'.length) : null`,
  )
}

/**
 * Taps a tab of the open entry, scrolled into the middle first (in a long editor the tab bar can
 * sit under the top edge after typing further down), and waits until its slide stands still in
 * place: the tab bar switches at once, the slide moves for 300 ms, and a tap on a button of the
 * slide while it moves misses it.
 */
export async function selectTab(
  instance: FlowInstance,
  tab: 'details' | 'extra' | 'history',
): Promise<void> {
  await instance.waitForDisplayed(`entry-tab-${tab}`)
  await instance.exec(
    `document.querySelector('[data-testid="entry-tab-' + arguments[0] + '"]').scrollIntoView({ block: 'center' })
     return true`,
    [tab],
  )
  await instance.click(`entry-tab-${tab}`)
  const deadlineMs = 5000
  const end = Date.now() + deadlineMs
  for (;;) {
    const last = await slideUnsettled(instance, tab)
    if (last === null) return
    if (Date.now() >= end) {
      throw new Error(
        `timed out after ${deadlineMs} ms waiting for the ${tab} slide to stand still (last seen: ${last})`,
      )
    }
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
}

/**
 * `null` when `tab`'s slide is the shown one, the swipe surface runs no transition and the slide
 * sits at the surface's left edge; otherwise what is still off. It reads what is on screen, not
 * Swiper's `animating`: a slide sent back before its transition got its first frame (an arrow key,
 * then a tap at once) makes WebKit cancel the transition without a `transitionend`, and Swiper,
 * which clears `animating` only on that event, keeps it set although nothing moves.
 */
async function slideUnsettled(
  instance: FlowInstance,
  tab: 'details' | 'extra' | 'history',
): Promise<string | null> {
  return instance.exec<string | null>(
    `const surface = document.querySelector('[data-testid="entry-tabs-swiper"]')
     const slide = document.querySelector('[data-testid="entry-panel-' + arguments[0] + '"]')
     if (!surface || !slide) return 'no swipe surface or slide'
     if (!slide.classList.contains('swiper-slide-active')) return 'another slide is shown'
     const wrapper = slide.parentElement
     const moving = typeof wrapper.getAnimations === 'function'
       ? wrapper.getAnimations().map((animation) => animation.transitionProperty || 'an animation')
       : []
     if (moving.length > 0) return 'the slides move (' + moving.join(', ') + ')'
     const off = slide.getBoundingClientRect().left - surface.getBoundingClientRect().left
     return Math.abs(off) > 1 ? 'the slide sits ' + Math.round(off) + ' px off' : null`,
    [tab],
  )
}

/** Whether this tab's slide has come to rest: active, and its left edge on the swipe surface's.
 * A click during the slide animation lets WebDriver scroll the surface sideways to reach the
 * moving target, which leaves the slides offset. */
export async function slideSettled(
  instance: FlowInstance,
  tab: 'details' | 'extra' | 'history',
): Promise<boolean> {
  return instance.exec<boolean>(
    `const slide = document.querySelector('[data-testid="entry-panel-' + arguments[0] + '"]')
     const surface = slide && slide.closest('.swiper')
     if (!slide || !surface || !slide.classList.contains('swiper-slide-active')) return false
     return Math.abs(slide.getBoundingClientRect().left - surface.getBoundingClientRect().left) < 1`,
    [tab],
  )
}

/**
 * Runs `change` in the tab Extra of the editor and returns to the tab Extra of the view. The view
 * only shows the attachments and the passkeys (their buttons stand disabled there); adding,
 * renaming and removing happen in the editor, where each change is saved at once and the draft
 * stays clean, so leaving asks nothing.
 */
export async function inEditorExtra(
  ctx: Pick<WaitContext, 'waitFor'>,
  instance: FlowInstance,
  change: () => Promise<void>,
): Promise<void> {
  await instance.click('passwords-edit')
  await instance.waitForDisplayed('passwords-editor')
  await selectTab(instance, 'extra')
  await ctx.waitFor('the editor slide Extra to rest', () =>
    slideSettled(instance, 'extra'),
  )
  await change()
  await instance.click('passwords-editor-cancel')
  await ctx.waitFor(
    'the editor to close',
    async () =>
      !(await instance.exec<boolean>(
        `return Boolean(document.querySelector('[data-testid="passwords-editor"]'))`,
      )),
  )
  await selectTab(instance, 'extra')
  await ctx.waitFor('the view slide Extra to rest', () =>
    slideSettled(instance, 'extra'),
  )
}

/** Whether the swipe surface shows this tab's slide: the slide follows the tab bar (spec 036 FR-002). */
export async function slideShows(
  instance: FlowInstance,
  tab: 'details' | 'extra' | 'history',
): Promise<boolean> {
  return instance.exec<boolean>(
    `const slide = document.querySelector('[data-testid="entry-panel-' + arguments[0] + '"]')
     return Boolean(slide && slide.classList.contains('swiper-slide-active'))`,
    [tab],
  )
}
