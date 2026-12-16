import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, openChat, connectProvider } from '../lib/flows.ts'
import { KEY, choose, isShown } from '../lib/settings.ts'
import { createProfile, setMember } from '../lib/agent-profiles.ts'
import {
  ALPHA_MODELS,
  BETA_MODELS,
  attribute,
  focusedTestId,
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

  await instance.click('chat-settings-trigger')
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
  // With "Standard" as the only profile there is nothing to choose, so the footer shows no select.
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

  await instance.click('chat-settings-trigger')
  await instance.waitForDisplayed('chat-model-picker')
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-model-row"]')),
    'a model row is offered without a model',
  )
  ctx.step('no model offered: the picker opens with an empty list')

  const checked = (mode: string) =>
    instance.exec<boolean>(
      `return document.querySelector('[data-testid="chat-permission-mode-${mode}"]')?.getAttribute('aria-checked') === 'true'`,
    )
  await instance.click('chat-permission-mode-trigger')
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

// US4: the profile select sits in the picker's footer. Changing the profile updates the list while
// the picker stays open (a nested select must not close the popover), and the panel keeps showing the
// levels of the model in use when the profile no longer offers it.
scenario('chat-model-picker-profile', {}, async (ctx) => {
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
  // A second profile that offers only Beta One; the chat reads the profiles when it mounts.
  const onlyBeta = await createProfile(instance, 'Only Beta')
  await setMember(instance, `model:${betaProvider}:beta-1`, onlyBeta)
  await openChat(instance)

  await instance.click('chat-settings-trigger')
  await instance.waitForDisplayed('chat-model-picker')
  await ctx.waitFor('the models of the chosen provider', () =>
    isShown(instance, rowSelector('alpha-1')),
  )
  await instance.waitForDisplayed('chat-profile-select')
  await ctx.waitFor('the panel to list the levels of Alpha One', async () => {
    return (await panelState(instance)) === 'selectable'
  })
  ctx.step('with two profiles the footer shows the select')

  await choose(instance, '#chat-profile-picker', onlyBeta)
  await ctx.waitFor(
    'the list to follow the profile',
    async () => !(await isShown(instance, rowSelector('alpha-1'))),
  )
  assert.ok(
    await isShown(instance, '[data-testid="chat-model-picker"]'),
    'choosing a profile closed the picker',
  )
  assert.ok(
    !(await isShown(
      instance,
      `[data-testid="chat-model-rail-${alphaProvider}"]`,
    )),
    'a provider whose models the profile excludes keeps its rail entry',
  )
  assert.ok(
    await isShown(instance, `[data-testid="chat-model-rail-${betaProvider}"]`),
  )
  assert.ok(await isShown(instance, rowSelector('beta-1')))
  assert.ok(
    !(await isShown(instance, rowSelector('beta-2'))),
    'a model the profile excludes is listed',
  )
  ctx.step('a profile change updates the list and keeps the picker open')

  // The model in use left the list; the chat keeps it and the panel keeps showing its levels.
  assert.equal(await panelState(instance), 'selectable')
  assert.ok(
    (await trigger(instance)).includes('Alpha One'),
    'the chat changed its model with the profile',
  )
  ctx.step('the panel keeps the levels of the model in use')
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

    await instance.click('chat-settings-trigger')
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
