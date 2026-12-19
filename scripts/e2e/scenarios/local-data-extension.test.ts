import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap } from '../lib/flows.ts'
import { openSettings, waitForLocation } from '../lib/settings.ts'
import { fixture, install, start } from '../lib/extensions.ts'
import type { Page } from '../lib/page.ts'

type Kind = { id: string; class: string; canClear: boolean }

/** The kind `id` as the list reports it now; `undefined` when it is not listed. */
async function listed(page: Page, id: string): Promise<Kind | undefined> {
  const overview = unwrap<{ kinds: Kind[] }>(
    'local_data_list',
    await page.invoke('local_data_list'),
  )
  return overview.kinds.find((kind) => kind.id === id)
}

/** Whether the button `hook` is disabled. */
async function disabled(page: Page, hook: string): Promise<boolean> {
  return page.exec<boolean>(
    `const button = document.querySelector('[data-testid="' + arguments[0] + '"]');
     return button !== null && button.disabled === true`,
    [hook],
  )
}

// Spec 112 US5 (T055, FR-014, FR-015, SC-009): an extension's device data falls into what its signed
// manifest declares safe (deleted with the normal confirmation) and the rest (at own risk). The rest
// is refused without the person's acknowledgement and by "delete everything"; on the page its delete
// button waits for the tick; after it the extension starts again.
scenario('local-data-extension', { timeoutMs: 240_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const extension = await install(page, fixture('e2e', 'local-data'))
  await start(page, extension)
  const cacheId = `extension-cache:${extension.id}`
  const dataId = `extension-data:${extension.id}`
  await ctx.waitFor(
    'both kinds of the extension with data',
    async () =>
      (await listed(page, cacheId))?.canClear === true &&
      (await listed(page, dataId))?.canClear === true,
    { timeoutMs: 20_000 },
  )
  assert.equal((await listed(page, cacheId))?.class, 'clearable')
  assert.equal((await listed(page, dataId))?.class, 'atOwnRisk')
  ctx.step('declared data is clearable, the rest at own risk')

  const refused = (await page.invoke('local_data_clear', {
    kindId: dataId,
    acknowledgeRisk: false,
  })) as { ok: boolean; error?: { kind?: string } }
  assert.equal(refused.ok, false, 'refused without the acknowledgement')
  assert.equal(refused.error?.kind, 'LocalDataNeedsAcknowledgement')
  const all = unwrap<unknown[]>(
    'local_data_clear_all',
    await page.invoke('local_data_clear_all', {
      kindIds: [dataId],
      includeShared: false,
    }),
  )
  assert.deepEqual(all, [], 'delete everything never takes it')
  assert.equal((await listed(page, dataId))?.canClear, true, 'still there')
  ctx.step('without the acknowledgement and by delete everything nothing goes')

  await openSettings(page)
  await page.click('settings-row-general.localData')
  await waitForLocation(page, 'general.localData')
  await page.waitForDisplayed('local-data-kind-extension-cache')
  await page.waitForDisplayed('local-data-reason-extension-data')
  await page.click('local-data-clear-extension-cache')
  await page.waitForDisplayed('local-data-clear-dialog')
  await page.click('local-data-clear-confirm')
  await ctx.waitFor(
    'the declared data to be gone',
    async () => (await listed(page, cacheId))?.canClear === false,
    { timeoutMs: 15_000 },
  )
  assert.equal((await listed(page, dataId))?.canClear, true, 'the rest stays')
  ctx.step('the declared data goes with the normal confirmation')

  await page.click('local-data-clear-extension-data')
  await page.waitForDisplayed('local-data-risk-dialog')
  await page.waitForDisplayed('local-data-risk-riskOnlyHere')
  assert.equal(
    await disabled(page, 'local-data-risk-confirm'),
    true,
    'the delete button waits for the tick',
  )
  await page.click('local-data-risk-acknowledge')
  await ctx.waitFor(
    'the delete button to be enabled',
    async () => !(await disabled(page, 'local-data-risk-confirm')),
    { timeoutMs: 5_000 },
  )
  await page.click('local-data-risk-confirm')
  await ctx.waitFor(
    'the data at own risk to be gone',
    async () => (await listed(page, dataId))?.canClear === false,
    { timeoutMs: 15_000 },
  )
  ctx.step('the rest goes after the ticked warning')

  await start(page, extension)
  ctx.step('the extension starts again')
})
