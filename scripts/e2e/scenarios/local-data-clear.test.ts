import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import { createAndUnlock } from '../lib/flows.ts'
import { isShown, openSettings, waitForLocation } from '../lib/settings.ts'
import { vaultFiles } from '../lib/vault-files.ts'

const VAULT = 'e2e-local-data'
const LOG_TIMEOUT_MS = 15_000

type Instance = Awaited<ReturnType<ScenarioContext['startInstance']>>

/** Lets the interface write one console line; the plugin forwards it to the log. */
async function consoleLine(instance: Instance, text: string): Promise<void> {
  await instance.exec(`console.error(arguments[0]); return true`, [text])
}

// Spec 112, quickstart steps 3 and 4 (US2): the page "Daten auf diesem Gerät" lists the diagnostic log,
// deleting it asks first, removes what was in it, and the log writes again afterwards; a protected kind
// offers no delete button.
scenario('local-data-clear', {}, async (ctx) => {
  const { passphrase } = ctx.credentials()
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: VAULT, passphrase })
  await consoleLine(instance, 'probe-before-delete')
  await ctx.waitFor(
    'the line in the log',
    () =>
      vaultFiles(instance.root).log(VAULT)?.includes('probe-before-delete') ===
      true,
    { timeoutMs: LOG_TIMEOUT_MS },
  )
  ctx.step('the log holds a line to delete')

  await openSettings(instance)
  await instance.click('settings-row-general.localData')
  await waitForLocation(instance, 'general.localData')
  await instance.waitForDisplayed('local-data-total')
  await instance.waitForDisplayed('local-data-kind-diagnostic-log')
  assert.equal(
    await isShown(instance, '[data-testid="local-data-clear-storage-tests"]'),
    false,
    'a protected kind offers no delete button',
  )
  ctx.step('the page lists the kinds; a protected kind has no delete button')

  await instance.click('local-data-clear-diagnostic-log')
  await instance.waitForDisplayed('local-data-clear-dialog')
  ctx.step('deleting asks first')

  await instance.click('local-data-clear-confirm')
  await ctx.waitFor(
    'the deleted line to be gone from the log',
    () =>
      vaultFiles(instance.root).log(VAULT)?.includes('probe-before-delete') !==
      true,
    { timeoutMs: LOG_TIMEOUT_MS },
  )
  ctx.step('the line is gone from the log')

  await consoleLine(instance, 'probe-after-delete')
  await ctx.waitFor(
    'the log to write again',
    () =>
      vaultFiles(instance.root).log(VAULT)?.includes('probe-after-delete') ===
      true,
    { timeoutMs: LOG_TIMEOUT_MS },
  )
  ctx.step('the log writes again')
})
