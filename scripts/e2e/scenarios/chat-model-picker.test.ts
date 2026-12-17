import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, openChat, connectProvider } from '../lib/flows.ts'
import { KEY, isShown } from '../lib/settings.ts'
import { createProfile } from '../lib/agent-profiles.ts'
import {
  ALPHA_MODELS,
  BETA_MODELS,
  attribute,
  focusedTestId,
  openPicker,
  panelState,
  pressed,
  rowSelector,
  starSelector,
  trigger,
} from '../lib/model-picker.ts'

// Spec 120: the composer's model picker. A provider rail narrows the list, a model click chooses the
// model and leaves the picker open, the panel shows the chosen model's levels and a level click sets
// it. Escape closes the picker and gives the focus back to the trigger.
scenario('chat-model-picker', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const beta = await ctx.provider(undefined, { models: BETA_MODELS })
  const alpha = await ctx.provider(undefined, { models: ALPHA_MODELS })

  await createAndUnlock(instance, { name: 'e2e-model-picker' })
  // Before opening the chat, which reads the provider list once when it mounts. The last connected
  // provider's first model is the one in use, so the picker opens on "Alpha".
  const betaProvider = (await connectProvider(instance, beta, 'Beta')).split(
    ':',
  )[0]
  const alphaProvider = (await connectProvider(instance, alpha, 'Alpha')).split(
    ':',
  )[0]
  await openChat(instance)

  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  await ctx.waitFor('the models of the chosen provider', () =>
    isShown(instance, rowSelector('alpha-1')),
  )
  assert.ok(await isShown(instance, rowSelector('alpha-2')))
  assert.ok(
    !(await isShown(instance, rowSelector('beta-1'))),
    'a model of another provider is listed',
  )
  assert.equal(
    await attribute(
      instance,
      `[data-testid="chat-model-rail-${alphaProvider}"]`,
      'aria-current',
    ),
    'true',
    'the provider of the model in use is selected',
  )
  // Profiles now scope agent rights; the chat has no active-profile selector.
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-profile-select"]')),
    'the profile select is shown with a single profile',
  )
  ctx.step('opens on the provider of the model in use')

  // The rail narrows the list to a provider.
  await instance.click(`chat-model-rail-${betaProvider}`)
  await ctx.waitFor('the models of Beta', () =>
    isShown(instance, rowSelector('beta-1')),
  )
  assert.ok(
    !(await isShown(instance, rowSelector('alpha-1'))),
    'the list still shows the other provider',
  )
  ctx.step('the rail narrows the list')

  // A click chooses the model; the picker stays open. Beta One reports no reasoning control (no
  // panel), Beta Two reports nothing yet (unknown).
  await instance.click(rowSelector('beta-1'))
  await ctx.waitFor('Beta One to be chosen', () =>
    pressed(instance, rowSelector('beta-1')),
  )
  assert.ok(
    await isShown(instance, '[data-testid="chat-model-picker"]'),
    'the picker closed on a model click',
  )
  assert.ok(
    (await trigger(instance)).includes('Beta One'),
    'the trigger names the new model',
  )
  await ctx.waitFor(
    'the panel to be empty for a model without a reasoning control',
    async () => (await panelState(instance)) === null,
  )
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-model-reasoning"]')),
    'the panel is shown for a model without a reasoning control',
  )
  ctx.step('a model click keeps the picker open; state hidden')

  await instance.click(rowSelector('beta-2'))
  await ctx.waitFor(
    'the panel to say the levels are not known yet',
    async () => (await panelState(instance)) === 'unknown',
  )
  ctx.step('panel state unknown')

  await instance.click(`chat-model-rail-${alphaProvider}`)
  await instance.click(rowSelector('alpha-2'))
  await ctx.waitFor(
    'the panel to say the model reasons on its own',
    async () => (await panelState(instance)) === 'managed',
  )
  ctx.step('panel state managed')

  await instance.click(rowSelector('alpha-1'))
  await ctx.waitFor(
    'the panel to list the levels',
    async () => (await panelState(instance)) === 'selectable',
  )
  const options = '[data-testid="chat-reasoning-option"]'
  const values = await instance.exec<string[]>(
    `return [...document.querySelectorAll(arguments[0])].map((el) => el.getAttribute('data-value'))`,
    [options],
  )
  assert.deepEqual(
    values,
    ['auto', 'low', 'high'],
    'Auto first, then the levels',
  )
  assert.equal(
    await attribute(instance, `${options}[data-value="auto"]`, 'aria-checked'),
    'true',
    'Auto is the effective level before one is chosen',
  )
  ctx.step('panel state selectable')

  // A level click applies at once: the trigger names it and the picker stays open.
  const highLabel = await instance.exec<string>(
    `return document.querySelector(arguments[0] + '[data-value="high"]')?.textContent?.trim() ?? ''`,
    [options],
  )
  await instance.click(`${options}[data-value="high"]`)
  await ctx.waitFor('the level to be checked', async () => {
    const checked = await attribute(
      instance,
      `${options}[data-value="high"]`,
      'aria-checked',
    )
    return checked === 'true'
  })
  assert.ok(
    (await trigger(instance)).includes(highLabel),
    'the trigger does not show the chosen level',
  )
  assert.ok(await isShown(instance, '[data-testid="chat-model-picker"]'))
  ctx.step('a level click sets the level')

  // Escape closes the picker and the focus returns to the trigger.
  await instance.typeToFocused(KEY.escape)
  await ctx.waitFor(
    'the picker to close',
    async () => !(await isShown(instance, '[data-testid="chat-model-picker"]')),
  )
  await ctx.waitFor(
    'the focus to return to the trigger',
    async () => (await focusedTestId(instance)) === 'chat-settings-trigger',
  )
  ctx.step('Escape closes the picker and returns the focus')
})

// FR-026, FR-028: with no model offered the model parts of the picker cannot be used, but the picker
// opens, because the approval mode in its footer can still be changed.
scenario('chat-model-picker-locked', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-model-picker-locked' })
  await openChat(instance)

  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  assert.equal(
    await instance.exec<number>(
      `return [...document.querySelectorAll('[data-testid="chat-model-row"]')].filter((row) => !/^delegate-[a-z0-9]+:not-(?:connected|installed)$/.test(row.getAttribute('data-value') ?? '')).length`,
    ),
    0,
    'a selectable model is offered without a configured provider',
  )
  ctx.step('no model offered: the picker opens with an empty list')

  const checked = (mode: string) =>
    instance.exec<boolean>(
      `return document.querySelector('[data-testid="chat-permission-mode-${mode}"]')?.getAttribute('aria-checked') === 'true'`,
    )
  await instance.exec(
    `document.querySelector('[data-testid="chat-permission-mode-trigger"]')?.focus()`,
  )
  await instance.typeToFocused(KEY.enter)
  await instance.waitForDisplayed('chat-permission-mode')
  assert.ok(await checked('manual'), 'the default mode is not manual')

  // A mode under the pointer shows its text without being chosen.
  const description = () =>
    instance.exec<string>(
      `return document.querySelector('[data-testid="chat-permission-mode-description"]')?.textContent ?? ''`,
    )
  const before = await description()
  await instance.exec(
    `document.querySelector('[data-testid="chat-permission-mode-plan"]').dispatchEvent(new PointerEvent('pointerenter', { bubbles: false }))`,
  )
  await ctx.waitFor(
    'the description of the plan mode',
    async () => (await description()) !== before,
  )
  assert.ok(await checked('manual'), 'a hover chose a mode')
  ctx.step('a hover shows the description without choosing')

  await instance.click('chat-permission-mode-auto')
  await ctx.waitFor('the auto mode to be set', () => checked('auto'))
  await instance.click('chat-permission-mode-plan')
  await ctx.waitFor('the plan mode to be set', () => checked('plan'))
  ctx.step('the approval mode can be changed in the picker')
})

// Agent profiles no longer filter the chat's model catalog or have a global active selection.
scenario('chat-model-picker-agent-profiles', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const beta = await ctx.provider(undefined, { models: BETA_MODELS })
  const alpha = await ctx.provider(undefined, { models: ALPHA_MODELS })

  await createAndUnlock(instance, { name: 'e2e-model-picker-profile' })
  const betaProvider = (await connectProvider(instance, beta, 'Beta')).split(
    ':',
  )[0]
  const alphaProvider = (await connectProvider(instance, alpha, 'Alpha')).split(
    ':',
  )[0]
  await createProfile(instance, 'Extra profile')
  await openChat(instance)

  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  await ctx.waitFor('the models of the chosen provider', () =>
    isShown(instance, rowSelector('alpha-1')),
  )
  assert.ok(
    await isShown(instance, '[data-testid="chat-model-picker"]'),
    'the picker closed after creating an agent profile',
  )
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-profile-select"]')),
    'the picker shows a global profile selector',
  )
  assert.ok(
    await isShown(instance, `[data-testid="chat-model-rail-${alphaProvider}"]`),
    'a provider disappeared after creating an agent profile',
  )
  assert.ok(
    await isShown(instance, `[data-testid="chat-model-rail-${betaProvider}"]`),
  )
  assert.ok(await isShown(instance, rowSelector('alpha-1')))
  assert.ok(await isShown(instance, rowSelector('alpha-2')))
  await instance.click(`chat-model-rail-${betaProvider}`)
  await ctx.waitFor('Beta models remain available', () =>
    isShown(instance, rowSelector('beta-1')),
  )
  assert.ok(await isShown(instance, rowSelector('beta-1')))
  assert.ok(await isShown(instance, rowSelector('beta-2')))
  ctx.step('agent profiles do not filter chat models or add a global selector')
})

// US5: on a compact window the picker is a drawer, with the providers as chips and no shortcut
// hints. The window manager is compact when the application window is narrow (not when an inner
// window is: `dock.test.ts`), which a desktop run cannot set, so this runs on a phone screen.
scenario(
  'chat-model-picker-compact',
  { needs: { phone: true } },
  async (ctx) => {
    const instance = await ctx.startInstance({ phoneScreen: true })
    const beta = await ctx.provider(undefined, { models: BETA_MODELS })
    const alpha = await ctx.provider(undefined, { models: ALPHA_MODELS })

    await createAndUnlock(instance, { name: 'e2e-model-compact' })
    const betaProvider = (await connectProvider(instance, beta, 'Beta')).split(
      ':',
    )[0]
    await connectProvider(instance, alpha, 'Alpha')
    await openChat(instance)
    await ctx.waitFor('the compact window', async () =>
      instance.exec<boolean>(
        `return document.querySelector('#__nuxt').__vue_app__.config.globalProperties.$pinia._s.get('windowManager').compact`,
      ),
    )

    await openPicker(instance)
    await instance.waitForDisplayed('chat-model-picker')
    await ctx.waitFor('the models of the chosen provider', () =>
      isShown(instance, rowSelector('alpha-1')),
    )
    const shortcuts = await instance.exec<number>(
      `return document.querySelectorAll('[data-testid="chat-model-row"][data-shortcut]').length`,
    )
    assert.equal(shortcuts, 0, 'a compact picker carries shortcut hints')
    ctx.step('the picker is a drawer without shortcut hints')

    // A chip narrows the list; a tap chooses the model; the drawer stays open.
    await instance.click(`chat-model-rail-${betaProvider}`)
    await ctx.waitFor('the models of Beta', () =>
      isShown(instance, rowSelector('beta-2')),
    )
    assert.ok(!(await isShown(instance, rowSelector('alpha-1'))))
    await instance.click(rowSelector('beta-2'))
    await ctx.waitFor('Beta Two to be chosen', () =>
      pressed(instance, rowSelector('beta-2')),
    )
    assert.ok(await isShown(instance, '[data-testid="chat-model-picker"]'))
    ctx.step('a chip narrows the list and a tap chooses a model')

    // A star is visible without hover on a touch screen, so a tap sets it.
    await instance.click(starSelector('beta-2'))
    await ctx.waitFor('the star to be set', async () =>
      pressed(instance, starSelector('beta-2')),
    )
    ctx.step('a tap sets a star')

    // The drawer has a close button.
    await instance.click('chat-model-picker-close')
    await ctx.waitFor(
      'the drawer to close',
      async () =>
        !(await isShown(instance, '[data-testid="chat-model-picker"]')),
    )
    ctx.step('the close button closes the drawer')
  },
)
