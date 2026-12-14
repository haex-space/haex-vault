/** Helpers of the "Meldungen" scenarios (spec 117): opening the page, reading its list, ending an instance. */
import assert from 'node:assert/strict'
import type { ScenarioContext } from './scenario.ts'
import { openLauncher } from './flows.ts'
import { PROCESS_END_LIMIT_MS } from './close-promises.ts'
import { runAction, waitForLocation } from './settings.ts'
import { errorToasts, successToasts } from './toasts.ts'

export type Instance = Awaited<ReturnType<ScenarioContext['startInstance']>>

export const WARNING_TOAST = '[data-sonner-toast][data-type="warning"]'
const TOASTS_GONE_MS = 30_000

export interface Listed {
  kind: string
  text: string
  source?: string
  /** The name of the extension that wrote it. */
  origin?: string
}

/** Closes the vault, which ends the app (spec 013), and lets go of the driver. */
export async function lock(instance: Instance): Promise<void> {
  await openLauncher(instance)
  await instance.press('lock-instance')
  await instance.waitForEnd(PROCESS_END_LIMIT_MS)
  await instance.stop()
}

export function toastsOf(
  instance: Instance,
  selector: string,
): Promise<string[]> {
  return instance.exec<string[]>(
    `return [...document.querySelectorAll(arguments[0])].map((toast) => toast.textContent || '')`,
    [selector],
  )
}

/** The entries of "Meldungen" as listed: their kind, source and text. */
export function listed(instance: Instance): Promise<Listed[]> {
  return instance.exec<Listed[]>(
    `return [...document.querySelectorAll('[data-testid="message-history-entry"]')].map((entry) => ({ kind: entry.dataset.kind ?? '', source: entry.dataset.source ?? '', text: (entry.textContent ?? '').trim() }))`,
  )
}

export async function openMessages(instance: Instance): Promise<void> {
  const opened = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: '/general/messages',
  })
  assert.ok(opened.ok, JSON.stringify(opened))
  await waitForLocation(instance, 'general.messages')
}

/** Waits until every toast of the three kinds is gone from the screen. */
export async function waitForToastsGone(
  ctx: ScenarioContext,
  instance: Instance,
): Promise<void> {
  await ctx.waitFor(
    'the toasts to be gone from the screen',
    async () =>
      (await errorToasts(instance)).length === 0 &&
      (await successToasts(instance)).length === 0 &&
      (await toastsOf(instance, WARNING_TOAST)).length === 0,
    { timeoutMs: TOASTS_GONE_MS },
  )
}
