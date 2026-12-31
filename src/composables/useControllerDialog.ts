import { onScopeDispose, readonly, ref, watch } from 'vue'
import { createPadReader, type PadAction } from '~/lib/controller/pad'
import { nearestInDirection, type Direction } from '~/lib/controller/spatial'

/**
 * Operating haex-vault's dialogs by game controller (spec 131, contracts/controller.md). A dialog
 * registers; while one is open and visible the controller is read, moves the focus, chooses and goes
 * back. Outside of that nothing is read (FR-001).
 */
export type ControllerDialog = {
  /** An element of the dialog; its `dialog` or `alertdialog` ancestor is the one operated. */
  root: () => HTMLElement | null | undefined
  open: () => boolean
  /** Which question it shows; a change starts over. */
  key?: () => unknown
  /** What B does: close, or give the answer that grants nothing. */
  back: () => void
}

const LAYERS = '[role="dialog"], [role="alertdialog"], [role="listbox"]'
const INITIAL = '[data-controller-initial]'
/** A list that renders only what is visible moves through its own rows. */
const VIRTUAL = '[data-controller-virtual]'
const CONTROLS =
  'button, a[href], input, textarea, select, [role="button"], [role="checkbox"], [role="switch"], ' +
  '[role="combobox"], [role="radio"], [role="option"], [tabindex]:not([tabindex="-1"])'
/** A dialog's own autofocus runs after it mounted; ours comes after that. */
const FOCUS_AFTER_MS = 80

const entries = new Set<ControllerDialog>()
/** A controller dialog is on the screen; extension frames are told (research R2). */
const dialogOpen = ref(false)
/** The controller was used last: it lasts until mouse, touch or keyboard, across dialogs. */
const active = ref(false)

export const controllerDialogOpen = readonly(dialogOpen)
export const controllerModeActive = readonly(active)

let frameRequest: number | null = null
let reader = createPadReader(0)
let shown: {
  entry: ControllerDialog
  key: unknown
  layer: HTMLElement
} | null = null
let focusAt: number | null = null
/** The dialog is back on top, with the focus where it was. */
let returned = false

function setActive(on: boolean): void {
  active.value = on
  showMode()
}

/** The focus ring shows in controller mode, and only while a dialog is operated. */
function showMode(): void {
  document.documentElement.toggleAttribute(
    'data-controller-mode',
    active.value && dialogOpen.value,
  )
}

function visible(element: Element): boolean {
  return (
    element.getClientRects().length > 0 &&
    getComputedStyle(element).visibility !== 'hidden'
  )
}

/** Whether `b` comes after `a` in the document: teleported dialogs and lists are drawn on top. */
function after(a: Node, b: Node): boolean {
  return Boolean(
    a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING,
  )
}

/** The topmost registered dialog that is on the screen, and the layer on top of it. */
function topmost() {
  let found: { entry: ControllerDialog; own: HTMLElement } | null = null
  for (const entry of entries) {
    if (!entry.open()) continue
    const root = entry.root()
    if (!root?.isConnected || !visible(root)) continue
    const own =
      root.closest<HTMLElement>('[role="dialog"], [role="alertdialog"]') ?? root
    if (!found || after(found.own, own)) found = { entry, own }
  }
  if (!found) return null
  const { entry, own } = found
  let layer = own
  for (const other of document.querySelectorAll<HTMLElement>(LAYERS))
    if (after(layer, other) && visible(other)) layer = other
  return { entry, own, layer }
}

function controls(layer: HTMLElement): HTMLElement[] {
  return [...layer.querySelectorAll<HTMLElement>(CONTROLS)].filter(
    (el) =>
      !el.matches(':disabled, [aria-disabled="true"], [aria-hidden="true"]') &&
      visible(el),
  )
}

function focused(layer: HTMLElement): HTMLElement | null {
  const el = document.activeElement
  return el instanceof HTMLElement && el !== layer && layer.contains(el)
    ? el
    : null
}

function focusOn(el: HTMLElement | undefined): void {
  el?.focus()
  el?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
}

function focusStart(layer: HTMLElement): void {
  focusOn(
    layer.querySelector<HTMLElement>(INITIAL) ??
      layer.querySelector<HTMLElement>('[aria-selected="true"]') ??
      controls(layer)[0],
  )
}

function scrolls(box: Element): boolean {
  return (
    box.scrollHeight > box.clientHeight &&
    /auto|scroll/.test(getComputedStyle(box).overflowY)
  )
}

/**
 * The closest box around `el` inside `layer` that has more content than it shows, else any such
 * box of the layer: a control in the footer has the long text beside it, not around it.
 */
function scroller(el: Element, layer: HTMLElement): HTMLElement | null {
  for (
    let at = el.parentElement;
    at && layer.contains(at);
    at = at.parentElement
  )
    if (scrolls(at)) return at
  return [...layer.querySelectorAll<HTMLElement>('*')].find(scrolls) ?? null
}

/** Offers the move to a virtual list; `true` when the list took it. */
function movedInList(el: HTMLElement, action: PadAction): boolean {
  const list = el.closest(VIRTUAL)
  if (!list) return false
  return !list.dispatchEvent(
    new CustomEvent('controller-move', { detail: action, cancelable: true }),
  )
}

function move(layer: HTMLElement, direction: Direction): void {
  const current = focused(layer)
  if (!current) return focusStart(layer)
  if (movedInList(current, direction)) return
  const others = controls(layer).filter((el) => el !== current)
  const next = nearestInDirection(
    current.getBoundingClientRect(),
    others.map((el) => el.getBoundingClientRect()),
    direction,
  )
  if (next !== null) return focusOn(others[next])
  // Nothing to move to: a long text still has to be readable.
  if (direction === 'up' || direction === 'down')
    scroller(current, layer)?.scrollBy({ top: direction === 'up' ? -80 : 80 })
}

function page(layer: HTMLElement, action: 'pageUp' | 'pageDown'): void {
  const current = focused(layer)
  if (!current || movedInList(current, action)) return
  const box = scroller(current, layer)
  if (!box) return
  box.scrollBy({ top: box.clientHeight * (action === 'pageUp' ? -0.8 : 0.8) })
  const { top, bottom } = box.getBoundingClientRect()
  focusOn(
    controls(box).find((el) => {
      const rect = el.getBoundingClientRect()
      return rect.top >= top && rect.bottom <= bottom
    }),
  )
}

function key(el: Element, name: 'Enter' | 'Escape'): void {
  el.dispatchEvent(
    new KeyboardEvent('keydown', {
      key: name,
      code: name,
      bubbles: true,
      cancelable: true,
    }),
  )
}

function activate(layer: HTMLElement): void {
  const el = focused(layer)
  if (!el) return focusStart(layer)
  // A select and its options act on the key, not on a click.
  if (el.matches('[role="combobox"], [role="option"]')) key(el, 'Enter')
  else el.click()
}

function act(action: PadAction, top: NonNullable<ReturnType<typeof topmost>>) {
  const { entry, own, layer } = top
  if (action === 'activate') activate(layer)
  else if (action === 'back') {
    if (layer === own) entry.back()
    else key(focused(layer) ?? layer, 'Escape')
  } else if (action === 'pageUp' || action === 'pageDown') page(layer, action)
  else move(layer, action)
}

/** One look at the dialogs and, if one is up, at the controllers. */
function tick(): void {
  frameRequest = null
  if (![...entries].some((entry) => entry.open())) {
    shown = null
    dialogOpen.value = false
    showMode()
    return
  }
  frameRequest = requestAnimationFrame(tick)
  const top = topmost()
  dialogOpen.value = top !== null
  showMode()
  if (!top) return
  const now = performance.now()
  const shownKey = top.entry.key?.()
  if (shown?.entry !== top.entry || shown.key !== shownKey) {
    reader.reset(now)
    focusAt = now + FOCUS_AFTER_MS
    returned = false
    // A reused dialog keeps the focus of the last question's answer: leave it before a press can.
    if (active.value) focusStart(top.layer)
  } else if (shown.layer !== top.layer) {
    // A dialog on top locks anew; a list opened from this one does not.
    if (top.layer.getAttribute('role') !== 'listbox') reader.reset(now)
    focusAt = now + FOCUS_AFTER_MS
    returned = top.layer === top.own
  }
  shown = { entry: top.entry, key: shownKey, layer: top.layer }

  const { actions, used } = reader.read(navigator.getGamepads?.() ?? [], now)
  if (!active.value) {
    if (!used) return
    // The first press, or a button held as the dialog appeared: switch on and do nothing else.
    setActive(true)
    reader.blockHeld()
    focusStart(top.layer)
    return
  }
  if (focusAt !== null && now >= focusAt) {
    focusAt = null
    if (!returned || !focused(top.layer)) focusStart(top.layer)
  }
  // A move made before the delayed focus is not taken back by it.
  if (actions.length) focusAt = null
  for (const action of actions) act(action, top)
}

function start(): void {
  if (frameRequest !== null) return
  reader = createPadReader(performance.now())
  shown = null
  frameRequest = requestAnimationFrame(tick)
}

/** Mouse, touch and keyboard end controller mode. Our own events are not trusted and do not. */
function onOtherInput(event: Event): void {
  if (!event.isTrusted) return
  if (event instanceof PointerEvent && event.type === 'pointermove') {
    if (event.movementX === 0 && event.movementY === 0) return
  }
  // A direction still held must not switch the mode back on.
  if (active.value) reader.awaitRelease()
  setActive(false)
}

let listening = false
function listenForOtherInput(): void {
  if (listening) return
  listening = true
  for (const type of ['pointerdown', 'pointermove', 'keydown', 'touchstart'])
    window.addEventListener(type, onOtherInput, {
      capture: true,
      passive: true,
    })
  window.addEventListener('gamepaddisconnected', () => {
    if (![...(navigator.getGamepads?.() ?? [])].some(Boolean)) setActive(false)
  })
}

export function useControllerDialog(dialog: ControllerDialog): void {
  listenForOtherInput()
  entries.add(dialog)
  watch(dialog.open, (open) => open && start(), { immediate: true })
  onScopeDispose(() => {
    entries.delete(dialog)
    start() // one more look, to switch off when this was the last one
  })
}
