import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 121 US5 (quickstart step 10): the row "Add provider" at the end of the list offers the
// vendors that are not connected and the OpenAI-compatible server. A vendor opens its view and
// stores nothing; the endpoint opens a short form whose wrong address stays under its field and
// creates nothing, and whose right address creates the provider and opens its view.
scenario('provider-add', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-add-vault' })
  const server = await ctx.provider()

  // Every vault holds the local models' provider from its creation on; only added ones count.
  const storedProviders = async () =>
    unwrap<{ id: string; kind: string; adapter: string | null }[]>(
      'list_providers',
      await instance.invoke('list_providers', {}),
    ).filter((p) => p.kind !== 'local')
  const openList = async () => {
    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/providers',
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await waitForLocation(instance, 'ai.providers')
    await instance.waitForDisplayed('provider-add')
  }

  await openList()
  await instance.click('provider-add')
  // The vendors are listed once the status of the programs is read, which takes a while on a cold runner.
  await instance.waitForDisplayed('provider-add-vendor-claude', 20_000)
  await instance.waitForDisplayed('provider-add-choose-endpoint')
  ctx.step('the row offers the unconnected vendors and the endpoint')

  await instance.click('provider-add-vendor-claude')
  await waitForLocation(instance, 'ai.providers.provider')
  // The view's state line truncates, which the driver does not call displayed: wait on the view.
  await instance.waitForDisplayed('provider-view-claude', 20_000)
  assert.equal(
    (await storedProviders()).length,
    0,
    'choosing a vendor stores nothing',
  )
  ctx.step('a vendor opens its view and nothing is stored')

  await openList()
  await instance.click('provider-add')
  await instance.click('provider-add-choose-endpoint')
  await instance.waitForDisplayed('provider-add-name')
  await instance.type('provider-add-name', 'added-endpoint')
  await instance.type('provider-add-address', 'ftp://wrong.example/v1')
  await instance.click('provider-add-submit')
  const problem = await instance.exec<string>(
    `return document.querySelector('[data-testid="provider-add-endpoint"] [role="alert"]')?.textContent?.trim() ?? ''`,
    [],
  )
  assert.ok(problem.length > 0, 'a wrong address says why under its field')
  assert.equal(
    (await storedProviders()).length,
    0,
    'a wrong address creates nothing',
  )
  ctx.step(`the wrong address reads: ${problem}`)

  await instance.click('provider-add-cancel')
  await instance.click('provider-add')
  await instance.click('provider-add-choose-endpoint')
  await instance.waitForDisplayed('provider-add-name')
  await instance.type('provider-add-name', 'added-endpoint')
  await instance.type('provider-add-address', `${server.baseUrl}/v1`)
  await instance.click('provider-add-submit')
  await waitForLocation(instance, 'ai.providers.provider')
  await instance.waitForDisplayed('model-server-address')
  const added = (await storedProviders()).filter(
    (p) => p.adapter === 'openai_compatible',
  )
  assert.equal(added.length, 1, 'the endpoint is stored once')
  ctx.step('the endpoint is created and its view opens')
})
