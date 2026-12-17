// Shared pieces of the model picker scenarios (spec 120): the stand-in models with the capabilities that
// give the reasoning panel each of its states, selectors for the picker's controls and small reads of its
// state. The scenarios themselves are in `chat-model-picker*.test.ts`.
import { KEY } from './settings.ts'
import type { isShown } from './settings.ts'
import type { Page } from './page.ts'

export type Hook = Parameters<typeof isShown>[0]

// The four states of the reasoning panel (spec 012), each from the `capabilities` the stand-in
// provider reports for a model. A model that reports none leaves the panel "unknown".
export const SELECTABLE = {
  effort: {
    supported: true,
    low: { supported: true },
    high: { supported: true },
  },
  thinking: { supported: true },
}
export const MANAGED = {
  effort: { supported: false },
  thinking: { supported: true },
}
export const UNAVAILABLE = {
  effort: { supported: false },
  thinking: { supported: false },
}

export const ALPHA_MODELS = [
  { id: 'alpha-1', displayName: 'Alpha One', capabilities: SELECTABLE },
  { id: 'alpha-2', displayName: 'Alpha Two', capabilities: MANAGED },
]
export const BETA_MODELS = [
  { id: 'beta-1', displayName: 'Beta One', capabilities: UNAVAILABLE },
  { id: 'beta-2', displayName: 'Beta Two' },
]

export const rowSelector = (modelId: string) =>
  `[data-testid="chat-model-row"][data-value$=":${modelId}"]`

export const trigger = (instance: Hook) =>
  instance.exec<string>(
    "return document.querySelector('[data-testid=\"chat-settings-trigger\"]')?.textContent?.trim() ?? ''",
  )

/** Opens the picker with the trigger's keyboard interaction. The Tauri WebDriver click for this
 * narrow composer control can miss its hit target on Linux; the trigger itself is still tested by
 * real keyboard input here, and model rows and controls use ordinary pointer clicks below. */
export async function openPicker(instance: Page): Promise<void> {
  await instance.exec(
    `document.querySelector('[data-testid="chat-settings-trigger"]')?.focus()`,
  )
  await instance.typeToFocused(KEY.enter)
}

export const panelState = (instance: Hook) =>
  instance.exec<string | null>(
    "return document.querySelector('[data-testid=\"chat-model-reasoning\"]')?.getAttribute('data-state') ?? null",
  )

export const pressed = (instance: Hook, selector: string) =>
  instance.exec<boolean>(
    `return document.querySelector(arguments[0])?.getAttribute('aria-pressed') === 'true'`,
    [selector],
  )

export const attribute = (instance: Hook, selector: string, name: string) =>
  instance.exec<string | null>(
    'return document.querySelector(arguments[0])?.getAttribute(arguments[1]) ?? null',
    [selector, name],
  )

export const focusedTestId = (instance: Hook) =>
  instance.exec<string | null>(
    'return document.activeElement?.getAttribute("data-testid") ?? null',
  )

export const starSelector = (modelId: string) =>
  `[data-testid="chat-model-star"][data-value$=":${modelId}"]`

/** The model ids of the rows shown, top to bottom. */
export const rowOrder = (instance: Hook) =>
  instance.exec<string[]>(
    `return [...document.querySelectorAll('[data-testid="chat-model-row"]')].map((el) => el.getAttribute('data-value').split(':').pop())`,
  )

/** Clicks a star the way a row's hover would reveal it: the button is hidden until hovered or focused. */
export const clickStar = (instance: Hook, modelId: string) =>
  instance.exec(`document.querySelector(arguments[0])?.click()`, [
    starSelector(modelId),
  ])

export const ctrl = (digit: number) => `${KEY.control}${digit}${KEY.release}`

/** The provider id behind the rail entry titled `name` (lower case). */
export async function railProvider(
  instance: Hook,
  name: string,
): Promise<string> {
  const id = await instance.exec<string | null>(
    `const entry = [...document.querySelectorAll('[data-testid^="chat-model-rail-"]')].find((el) => el.getAttribute('title')?.toLowerCase() === arguments[0])
     return entry ? entry.getAttribute('data-testid').slice('chat-model-rail-'.length) : null`,
    [name],
  )
  if (id === null) throw new Error(`no rail entry for the provider ${name}`)
  return id
}

/** Presses Tab until the focus is on an element matching `selector`; fails after `limit` presses. */
export async function tabTo(instance: Page, selector: string, limit = 20) {
  for (let i = 0; i < limit; i++) {
    await instance.typeToFocused(KEY.tab)
    const there = await instance.exec<boolean>(
      'return document.activeElement?.matches(arguments[0]) === true',
      [selector],
    )
    if (there) return
  }
  throw new Error(`Tab did not reach ${selector} within ${limit} presses`)
}
