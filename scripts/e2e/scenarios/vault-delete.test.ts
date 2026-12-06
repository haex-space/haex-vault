import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import { createAndUnlock, openLauncher, unwrap } from '../lib/flows.ts'
import { typeChecked } from '../lib/fields.ts'
import { PROCESS_END_LIMIT_MS } from '../lib/close-promises.ts'
import { vaultFiles } from '../lib/vault-files.ts'

type Instance = Awaited<ReturnType<ScenarioContext['startInstance']>>

const CONFIRM = '[data-testid="landing-delete-confirm"]'

/** Closes the vault, which ends the app (spec 013), and lets go of the driver. */
async function lock(instance: Instance): Promise<void> {
  await openLauncher(instance)
  await instance.press('lock-instance')
  await instance.waitForEnd(PROCESS_END_LIMIT_MS)
  await instance.stop()
}

function confirmDisabled(instance: Instance): Promise<boolean> {
  return instance.exec<boolean>(
    `return document.querySelector('${CONFIRM}').disabled`,
  )
}

async function listed(instance: Instance): Promise<string[]> {
  return unwrap<{ name: string }[]>(
    'list_instances',
    await instance.invoke('list_instances'),
  ).map((vault) => vault.name)
}

// Spec 001 US6 (FR-023a–f, SC-008/009), on the desktop and on Android: a vault chosen on the start
// page is deleted only once its exact name is typed; its whole folder goes, the other vault stays and
// still opens.
scenario('vault-delete', { needs: { closeBehavior: 'exit' } }, async (ctx) => {
  const { passphrase } = ctx.credentials()
  const first = await ctx.startInstance()
  await createAndUnlock(first, { name: 'anna', passphrase })
  await lock(first)
  const second = await ctx.startInstance({ reusesRoot: first.root })
  await createAndUnlock(second, { name: 'ben', passphrase })
  await lock(second)
  ctx.step('two vaults on the device')

  const start = await ctx.startInstance({ reusesRoot: first.root })
  await start.click('[data-testid="landing-vault"] [role="combobox"]')
  await start.click('[role="option"][data-value="anna"]')
  await start.click('landing-vault-delete')
  await start.waitForDisplayed('landing-delete-name')
  assert.equal(await confirmDisabled(start), true, 'enabled before a name')
  await typeChecked(start, 'landing-delete-name', 'Anna')
  assert.equal(await confirmDisabled(start), true, 'enabled for "Anna"')
  await typeChecked(start, 'landing-delete-name', 'anna')
  assert.equal(await confirmDisabled(start), false, 'disabled for "anna"')
  ctx.step('the deletion waits for the exact name')

  await start.click(CONFIRM)
  await ctx.waitFor('the deleted vault to leave the choice', async () => {
    const closed = await start.exec<boolean>(
      `return document.querySelector('${CONFIRM}') === null`,
    )
    return closed && !(await listed(start)).includes('anna')
  })
  assert.deepEqual(await listed(start), ['ben'])
  const vault = vaultFiles(start.root)
  assert.equal(vault.exists('anna'), false, 'the folder of anna is left')
  assert.equal(vault.exists('ben'), true, 'the folder of ben is gone')
  ctx.step('the vault and its folder are gone')

  unwrap(
    'open_instance',
    await start.invoke('open_instance', { args: { name: 'ben', passphrase } }),
  )
  ctx.step('the other vault still opens')
})
