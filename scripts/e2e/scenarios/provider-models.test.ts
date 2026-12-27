import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 121 FR-020 to FR-023 (quickstart step 10): the Models part of a provider's view. A model is
// hidden by its switch and stays in the list; neither the switch nor a star moves it; a refresh does not bring it
// back; a model is added by its identifier and kept through a refresh; an identifier that is listed
// already is explained under its field; "Disable all" and "Enable all" act on every model listed.
scenario('provider-models', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-models-vault' })
  const server = await ctx.provider(undefined, {
    models: [
      { id: 'alpha-one', displayName: 'Alpha' },
      { id: 'beta-two', displayName: 'Beta' },
    ],
  })

  const added = unwrap<{ provider: { id: string } }>(
    'add_provider',
    await instance.invoke('add_provider', {
      args: {
        kind: 'api_key',
        name: 'models-endpoint',
        adapter: 'openai_compatible',
        baseUrl: `${server.baseUrl}/v1`,
        apiKey: randomUUID(),
      },
    }),
  )
  const id = added.provider.id

  const models = async () =>
    unwrap<{ name: string; hidden: boolean; userAdded: boolean }[]>(
      'list_provider_models',
      await instance.invoke('list_provider_models', { providerId: id }),
    )
  const byName = async (name: string) => {
    const found = (await models()).find((m) => m.name === name)
    assert.ok(found, `the model ${name} is listed`)
    return found
  }
  /** Whether the refresh button is idle again: the refresh has stored its result and the view reloaded. */
  const refreshIdle = () =>
    instance.exec<boolean>(
      `const b = document.querySelector('[data-testid="model-server-refresh"]'); return !!b && !b.disabled`,
      [],
    )
  const text = (hook: string) =>
    instance.exec<string>(
      `return document.querySelector('[data-testid="' + arguments[0] + '"]')?.textContent ?? ''`,
      [hook],
    )

  const opened = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: `/ai/providers/${id}`,
  })
  assert.ok(opened.ok, JSON.stringify(opened))
  await waitForLocation(instance, 'ai.providers.provider')
  await instance.waitForDisplayed('provider-models-counts')
  const counts = await text('provider-models-counts')
  assert.match(counts, /2/, `the summary counts two models: ${counts}`)
  ctx.step('the view lists the endpoint models with their counts')

  /** The models as the view lists them, top to bottom. */
  const rows = () =>
    instance.exec<string[]>(
      `return [...document.querySelectorAll('[data-testid="provider-models-list"] [data-testid="provider-model-row"]')].map((r) => r.dataset.model)`,
      [],
    )
  const attribute = (hook: string, name: string) =>
    instance.exec<string | null>(
      `return document.querySelector('[data-testid="' + arguments[0] + '"]')?.getAttribute(arguments[1]) ?? null`,
      [hook, name],
    )
  assert.deepEqual(await rows(), ['alpha-one', 'beta-two'])

  await instance.click('provider-model-star-beta-two')
  await ctx.waitFor(
    'the model is starred',
    async () =>
      (await attribute('provider-model-star-beta-two', 'aria-pressed')) ===
      'true',
  )
  assert.deepEqual(await rows(), ['alpha-one', 'beta-two'])
  /** How the star of a model is painted inside its outline. */
  const starFill = (model: string) =>
    instance.exec<string>(
      `const p = document.querySelector('[data-testid="provider-model-star-' + arguments[0] + '"] svg path'); return p ? getComputedStyle(p).fill : 'no path in the star'`,
      [model],
    )
  assert.equal(await starFill('alpha-one'), 'none', 'a plain star is hollow')
  const filled = await starFill('beta-two')
  assert.match(filled, /^(rgb|oklch|color)/, `a favorite is filled: ${filled}`)
  ctx.step('a star is filled and does not move the model')

  await instance.click('provider-model-switch-alpha-one')
  await ctx.waitFor(
    'the model is hidden',
    async () => (await byName('alpha-one')).hidden,
  )
  await ctx.waitFor(
    'the view shows the model as switched off',
    async () =>
      (await attribute('provider-model-switch-alpha-one', 'aria-checked')) ===
      'false',
  )
  assert.deepEqual(await rows(), ['alpha-one', 'beta-two'])
  assert.equal((await models()).length, 2, 'hiding deletes nothing')
  ctx.step('the switch hides a model; it stays listed in its place')

  await instance.click('model-server-refresh')
  await ctx.waitFor('the refresh ended', async () => {
    const reads = server
      .requests()
      .filter((r) => r.path.startsWith('/v1/models'))
    // The request arriving is not the refresh storing its result: wait for the button to idle.
    return reads.length >= 2 && (await refreshIdle())
  })
  assert.equal(
    (await byName('alpha-one')).hidden,
    true,
    'a refresh does not bring a hidden model back',
  )
  ctx.step('a refresh keeps it hidden')

  await instance.type('provider-model-add-id', 'alpha-one')
  await ctx.waitFor(
    'a listed identifier is explained under its field',
    async () =>
      /already in the list|schon in der Liste/.test(
        await instance.exec<string>(
          `return document.querySelector('[data-testid="provider-model-add-form"]')?.textContent ?? ''`,
          [],
        ),
      ),
  )
  assert.equal((await models()).length, 2, 'nothing was added')
  await instance.exec(
    `const el = document.querySelector('[data-testid="provider-model-add-id"]'); el.focus(); el.select()`,
    [],
  )
  await instance.type('provider-model-add-id', 'gamma-three')
  await instance.type('provider-model-add-name', 'Gamma')
  await instance.click('provider-model-add')
  await ctx.waitFor('the model is added', async () =>
    (await models()).some((m) => m.name === 'Gamma' && m.userAdded),
  )
  ctx.step('a model is added by its identifier; a listed one is refused')

  await instance.click('model-server-refresh')
  await ctx.waitFor('the second refresh ended', async () => {
    const reads = server
      .requests()
      .filter((r) => r.path.startsWith('/v1/models'))
    // The request arriving is not the refresh storing its result: wait for the button to idle.
    return reads.length >= 3 && (await refreshIdle())
  })
  assert.ok(
    (await models()).some((m) => m.name === 'Gamma'),
    'an added model stays through a refresh',
  )
  ctx.step('an added model stays through a refresh')

  await instance.click('provider-models-disable-all')
  await ctx.waitFor('every model is hidden', async () =>
    (await models()).every((m) => m.hidden),
  )
  await instance.waitForDisplayed('provider-models-all-hidden')
  await instance.click('provider-models-enable-all')
  await ctx.waitFor('every model is shown', async () =>
    (await models()).every((m) => !m.hidden),
  )
  ctx.step('"Disable all" and "Enable all" act on every listed model')

  await instance.click('provider-model-remove-Gamma')
  await ctx.waitFor(
    'the added model is removed',
    async () => !(await models()).some((m) => m.name === 'Gamma'),
  )
  ctx.step('an added model can be removed')
})
