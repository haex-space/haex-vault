import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap } from '../lib/flows.ts'
import {
  fixture,
  install,
  openFromLauncher,
  probeRequest,
  start,
} from '../lib/extensions.ts'

const AGENT_TOOLS_KEY =
  '8f62b28601741e95513b05ee6a7b2b44de0680432d52c6d94de2139dec841264'

// Spec 017, US3, T072 (quickstart §4): reading another extension's table asks the user; "Erlauben"
// without "Merken" holds for this run, with "Merken" it survives a restart, "Verweigern" answers
// 1002, and revoking in the settings asks again.
scenario('extension-permission-prompt', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const device = group.device('anna/laptop')
  let page = device.page
  const dataExtension = await install(page, fixture('e2e', 'agent-tools'))
  const probe = await install(page, fixture('e2e', 'probe'))
  // The extension's entries table exists once its migration has run.
  await start(page, dataExtension)
  await openFromLauncher(page, probe)

  const entries = `${AGENT_TOOLS_KEY}__agent-tools__entries`
  const read = (table: string) =>
    probeRequest(page, probe, 'extension_database_query', {
      sql: `SELECT * FROM "${table}"`,
      params: [],
    })

  assert.equal((await read(entries)).error?.code, 1004)
  await page.waitForDisplayed('extension-permission-request', 10_000)
  await page.click(
    '[data-testid="extension-permission-request"] [role="checkbox"]',
  )
  await page.click('extension-permission-allow')
  assert.equal((await read(entries)).error, undefined, 'allowed once')
  ctx.step('allowed without remembering')

  await device.restart()
  page = device.page
  await openFromLauncher(page, probe)
  assert.equal((await read(entries)).error?.code, 1004, 'asked after restart')
  await page.click('extension-permission-allow')
  assert.equal((await read(entries)).error, undefined, 'allowed and remembered')
  ctx.step('allowed and remembered')

  await device.restart()
  page = device.page
  await openFromLauncher(page, probe)
  assert.equal(
    (await read(entries)).error,
    undefined,
    'remembered across a restart',
  )
  const views = unwrap<Array<{ id?: string; target: string }>>(
    'extension_permissions_list',
    await page.invoke('extension_permissions_list', { extensionId: probe.id }),
  )
  const remembered = views.find((v) => v.target === entries)
  assert.ok(remembered?.id, JSON.stringify(views))
  unwrap(
    'extension_permission_remove',
    await page.invoke('extension_permission_remove', {
      args: { extensionId: probe.id, permissionId: remembered.id },
    }),
  )
  assert.equal((await read(entries)).error?.code, 1004, 'revoked asks again')
  await page.click('extension-permission-deny')
  assert.equal((await read(entries)).error?.code, 1002, 'denied')
  ctx.step('revoked and denied')
})
