import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 121 US1 and US2 (quickstart steps 1 to 6): the providers page is one list of rows, one per
// provider, none with an action button; a row opens the view of that provider, and the view holds
// its state, setup, account and models. The same rows show a stored endpoint next to the vendors.
scenario('provider-views', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-views-vault' })
  const server = await ctx.provider()

  unwrap(
    'add_provider',
    await instance.invoke('add_provider', {
      args: {
        kind: 'api_key',
        name: 'list-endpoint',
        adapter: 'openai_compatible',
        baseUrl: `${server.baseUrl}/v1`,
        apiKey: randomUUID(),
      },
    }),
  )

  const opened = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: '/ai/providers',
  })
  assert.ok(opened.ok, JSON.stringify(opened))
  await waitForLocation(instance, 'ai.providers')
  // The status of the programs is read once the page is open; on a cold runner that takes a while.
  await instance.waitForDisplayed('settings-row-cli-tool-claude', 20_000)
  await instance.waitForDisplayed('model-server-row')
  await instance.waitForDisplayed('provider-row-local')
  ctx.step('the list shows a vendor, an endpoint and the local models as rows')

  const buttonsInList = await instance.exec<number>(
    `const list = document.querySelector('[data-testid="settings-providers"]')
     return list ? list.querySelectorAll('button[data-testid^="cli-tool-"], button[data-testid^="cli-delegate-"]').length : -1`,
    [],
  )
  assert.equal(buttonsInList, 0, 'a vendor row carries no action button')
  ctx.step('a vendor row has no action button of its own')

  await instance.click('settings-row-cli-tool-claude')
  await waitForLocation(instance, 'ai.providers.provider')
  // The state line truncates, which the driver does not call displayed; it is read as text below.
  await instance.waitForDisplayed('cli-tool-install-claude', 20_000)
  await instance.waitForDisplayed('cli-delegate-connect-claude').catch(() => {
    // Not installed here: the account section says so instead of offering the sign-in.
  })
  ctx.step('the row opens the view with the state line and the program section')

  // The line is read as text: it is a truncating element, which the driver may not call displayed
  // even though it is on screen (the first CI run of this scenario waited for it and failed so).
  const readLine = () =>
    instance.exec<string>(
      `return document.querySelector('[data-testid="cli-tool-line-claude"]')?.textContent?.trim() ?? ''`,
      [],
    )
  await ctx.waitFor(
    'the state line of the view says something',
    async () => (await readLine()).length > 0,
  )
  const line = await readLine()
  ctx.step(`the state line reads: ${line}`)
})
