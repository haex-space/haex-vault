import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 121 FR-013, FR-014 (quickstart steps 7 and 8): a provider has a switch at the end of the
// Status row of its view and none on its list row; switching it off keeps its key and models and
// the list row says so; the view takes a display name that the row and the lists then show, and an empty name clears it.
scenario('provider-enabled', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-enabled-vault' })
  const server = await ctx.provider()

  const added = unwrap<{ provider: { id: string } }>(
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
  const id = added.provider.id

  const provider = async () => {
    const all = unwrap<
      {
        id: string
        name: string
        enabled: boolean
        displayName: string | null
      }[]
    >('list_providers', await instance.invoke('list_providers', {}))
    const found = all.find((p) => p.id === id)
    assert.ok(found, `the provider ${id} is listed`)
    return found
  }

  const openList = async () => {
    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/providers',
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await waitForLocation(instance, 'ai.providers')
    await instance.waitForDisplayed('model-server-row')
  }
  const rowSaysOff = async () =>
    (await instance.exec<boolean>(
      `const row = document.querySelector('[data-testid="model-server-row"]')
       return Boolean(row) && /Switched off|Ausgeschaltet/.test(row.textContent ?? '')`,
      [],
    )) === true

  await openList()
  const switchesInList = await instance.exec<number>(
    `return document.querySelectorAll('[data-testid="settings-providers"] [role="switch"]').length`,
    [],
  )
  assert.equal(switchesInList, 0, 'the list rows carry no switch')
  ctx.step('the list rows carry no switch')

  await instance.click('model-server-row')
  await waitForLocation(instance, 'ai.providers.provider')
  await instance.waitForDisplayed(`provider-switch-${id}`)
  assert.equal((await provider()).enabled, true, 'a new provider is on')
  ctx.step('the Status row of the view has the switch, and it is on')

  await instance.click(`provider-switch-${id}`)
  await ctx.waitFor(
    'the provider is switched off',
    async () => !(await provider()).enabled,
  )
  await openList()
  await ctx.waitFor('the list row says it is switched off', rowSaysOff)
  ctx.step('the switch turns the provider off and the list row says so')

  await instance.click('model-server-row')
  await waitForLocation(instance, 'ai.providers.provider')
  await instance.waitForDisplayed(`provider-switch-${id}`)
  await instance.click(`provider-switch-${id}`)
  await ctx.waitFor(
    'the provider is switched on again',
    async () => (await provider()).enabled,
  )
  ctx.step('switching it on again restores it')

  await instance.waitForDisplayed('provider-display-name')
  await instance.type('provider-display-name', 'Work server\uE007')
  await ctx.waitFor('the display name is stored and shown', async () => {
    const now = await provider()
    return now.displayName === 'Work server' && now.name === 'Work server'
  })
  ctx.step('the view takes a display name; it is the name shown everywhere')

  // The view learns the stored name through a separately batched event: clearing before it has
  // reloaded would look like "unchanged" to the field and be skipped. The group title of the view
  // shows the reloaded name (the field's own text is not part of the page text).
  await ctx.waitFor(
    'the view shows the stored name and its field is enabled again',
    async () =>
      (await instance.exec<boolean>(
        `const field = document.querySelector('[data-testid="provider-display-name"]')
         return Boolean(field) && !field.disabled && (document.body.textContent ?? '').includes('Work server')`,
        [],
      )) === true,
  )

  // Backspace once per character of the name, then Enter.
  await instance.type(
    'provider-display-name',
    `${'\uE003'.repeat('Work server'.length)}\uE007`,
  )
  await ctx.waitFor('an empty name clears it', async () => {
    const now = await provider()
    return now.displayName === null && now.name === 'list-endpoint'
  })
  ctx.step('an empty display name brings the given name back')
})
