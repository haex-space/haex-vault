import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import { createAndUnlock, openLauncher, unwrap } from '../lib/flows.ts'
import { isShown, openSettings, waitForLocation } from '../lib/settings.ts'
import { vaultFiles } from '../lib/vault-files.ts'

const VAULT = 'e2e-local-data'
const LOG_TIMEOUT_MS = 15_000
const PROCESS_END_LIMIT_MS = 15_000

type Instance = Awaited<ReturnType<ScenarioContext['startInstance']>>

/** The bytes the page lists for the diagnostic log. */
async function logBytes(instance: Instance): Promise<number> {
  const overview = unwrap<{ kinds: Array<{ id: string; bytes: number }> }>(
    'local_data_list',
    await instance.invoke('local_data_list'),
  )
  const kind = overview.kinds.find((entry) => entry.id === 'diagnostic-log')
  assert.ok(kind, 'the diagnostic log is listed')
  return kind.bytes
}

/** Lets the interface write one console line; the plugin forwards it to the log. */
async function consoleLine(instance: Instance, text: string): Promise<void> {
  await instance.exec(`console.error(arguments[0]); return true`, [text])
}

// Spec 112, quickstart steps 3 and 4 (US2): the page "Daten auf diesem Gerät" lists the diagnostic log,
// deleting it asks first, removes what was in it and the listed size drops, and the log writes again after
// the vault is locked and unlocked; a protected kind offers no delete button.
scenario('local-data-clear', {}, async (ctx) => {
  const { passphrase } = ctx.credentials()
  let instance = await ctx.startInstance()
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
  const bytesBefore = await logBytes(instance)
  assert.ok(bytesBefore > 0, 'the log has a size before the deletion')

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
  assert.ok(
    (await logBytes(instance)) < bytesBefore,
    'the listed size dropped after the deletion',
  )
  ctx.step('the listed size dropped')

  // Lock (the application ends) and unlock the same vault again, as a person does.
  await openLauncher(instance)
  await instance.press('lock-instance')
  await instance.waitForEnd(PROCESS_END_LIMIT_MS)
  await instance.stop()
  instance = await ctx.startInstance({ reusesRoot: instance.root })
  unwrap(
    'open_instance',
    await instance.invoke('open_instance', {
      args: { name: VAULT, passphrase },
    }),
  )
  ctx.step('locked and unlocked again')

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
