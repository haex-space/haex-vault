import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 121 FR-016 to FR-019 (quickstart step 9): the view of an endpoint changes its address and
// its key. A wrong address stays under its field and is not stored; a change is followed by a read
// of the models; a failed read keeps the models read before; the key is never sent back out.
scenario('provider-connection', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-connection-vault' })
  const server = await ctx.provider()
  const key = `secret-${randomUUID()}`

  const added = unwrap<{ provider: { id: string }; modelCount: number | null }>(
    'add_provider',
    await instance.invoke('add_provider', {
      args: {
        kind: 'api_key',
        name: 'connection-endpoint',
        adapter: 'openai_compatible',
        baseUrl: `${server.baseUrl}/v1`,
        apiKey: key,
      },
    }),
  )
  const id = added.provider.id
  assert.ok((added.modelCount ?? 0) > 0, 'the endpoint listed models at add')

  const stored = async () => {
    const all = unwrap<
      { id: string; baseUrl: string | null; hasCredentials: boolean }[]
    >('list_providers', await instance.invoke('list_providers', {}))
    const found = all.find((p) => p.id === id)
    assert.ok(found, `the provider ${id} is listed`)
    return found
  }
  const modelCount = async () =>
    unwrap<unknown[]>(
      'list_provider_models',
      await instance.invoke('list_provider_models', { providerId: id }),
    ).length
  const rowText = () =>
    instance.exec<string>(
      `const field = document.querySelector('[data-testid="model-server-address"]')
       return (field?.closest('li') ?? field?.parentElement?.parentElement)?.textContent ?? ''`,
      [],
    )
  // The controls are disabled while a change and its read of the models run: an edit or a click
  // before they are enabled again is lost.
  const waitIdle = () =>
    ctx.waitFor('the connection controls are enabled again', () =>
      instance.exec<boolean>(
        `const ids = ['model-server-address', 'model-server-key', 'model-server-key-clear']
         return ids.every((id) => {
           const el = document.querySelector('[data-testid="' + id + '"]')
           return el === null || !el.disabled
         })`,
        [],
      ),
    )
  const typeAddress = async (text: string) => {
    await waitIdle()
    // Select what is there, then type over it and confirm.
    await instance.exec(
      `const el = document.querySelector('[data-testid="model-server-address"]'); el.focus(); el.select()`,
      [],
    )
    await instance.type('model-server-address', `${text}\uE007`)
  }

  const opened = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: `/ai/providers/${id}`,
  })
  assert.ok(opened.ok, JSON.stringify(opened))
  await waitForLocation(instance, 'ai.providers.provider')
  await instance.waitForDisplayed('model-server-address')
  const before = await stored()
  ctx.step('the endpoint view shows the address and the key row')

  await typeAddress('192.168.1.20:11434')
  await ctx.waitFor(
    'a wrong address shows its problem under the field',
    async () => /http:\/\/ (or|oder) https:\/\//.test(await rowText()),
  )
  assert.equal(
    (await stored()).baseUrl,
    before.baseUrl,
    'a wrong address is not stored',
  )
  ctx.step('a wrong address is explained under its field and not stored')

  const models = await modelCount()
  await typeAddress('http://127.0.0.1:1/v1')
  await ctx.waitFor(
    'the address is stored although the read failed',
    async () => (await stored()).baseUrl === 'http://127.0.0.1:1/v1',
  )
  // The address is stored before the read; the models are checked once the read has ended.
  await waitIdle()
  assert.equal(
    await modelCount(),
    models,
    'a failed read keeps the models read before',
  )
  ctx.step('an unreachable address is kept and the earlier models stay')

  const reads = server.requests().length
  await typeAddress(`${server.baseUrl}/v1`)
  await ctx.waitFor(
    'the models are read again from the new address',
    async () =>
      (await stored()).baseUrl === `${server.baseUrl}/v1` &&
      server.requests().length > reads,
  )
  ctx.step('a good address is stored and followed by a read')

  const wire = JSON.stringify(await stored())
  assert.ok(!wire.includes(key), `the key never comes back out: ${wire}`)
  await waitIdle()
  await instance.click('model-server-key-clear')
  await ctx.waitFor(
    'the key is removed',
    async () => !(await stored()).hasCredentials,
  )
  ctx.step('the key is write-only and can be removed')
})
