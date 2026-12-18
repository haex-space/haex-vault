import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, openChat, connectProvider } from '../lib/flows.ts'
import { KEY, isShown } from '../lib/settings.ts'
import {
  ALPHA_MODELS,
  BETA_MODELS,
  attribute,
  clickStar,
  ctrl,
  focusedTestId,
  panelState,
  pressed,
  railProvider,
  rowOrder,
  rowSelector,
  openPicker,
  starSelector,
  tabTo,
  trigger,
} from '../lib/model-picker.ts'

// US2: stars, the Favorites view and Ctrl+1 to Ctrl+5.
scenario('chat-model-picker-favorites', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const beta = await ctx.provider(undefined, { models: BETA_MODELS })
  const alpha = await ctx.provider(undefined, { models: ALPHA_MODELS })

  await createAndUnlock(instance, { name: 'e2e-model-favorites' })
  await connectProvider(instance, beta, 'Beta')
  await connectProvider(instance, alpha, 'Alpha')
  await openChat(instance)

  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  await ctx.waitFor('the models of the chosen provider', () =>
    isShown(instance, rowSelector('alpha-1')),
  )
  // The stars unlock once the favorites have been read.
  await ctx.waitFor('the stars to unlock', async () =>
    instance.exec<boolean>(
      `return document.querySelector(arguments[0])?.disabled === false`,
      [starSelector('alpha-2')],
    ),
  )
  assert.deepEqual(await rowOrder(instance), ['alpha-1', 'alpha-2'])

  // Starring does not choose: the model in use stays Alpha One, the picker stays open.
  await clickStar(instance, 'alpha-2')
  await ctx.waitFor('the star to be set', async () =>
    pressed(instance, starSelector('alpha-2')),
  )
  assert.ok(
    (await trigger(instance)).includes('Alpha One'),
    'starring a model chose it',
  )
  assert.ok(await isShown(instance, '[data-testid="chat-model-picker"]'))
  ctx.step('a star does not choose the model')

  // The second star is on a model of the other provider (the first star goes first).
  await instance.click(
    `chat-model-rail-${await railProvider(instance, 'beta')}`,
  )
  await ctx.waitFor('the models of Beta', () =>
    isShown(instance, rowSelector('beta-2')),
  )
  await clickStar(instance, 'beta-2')
  await ctx.waitFor('the second star to be set', async () =>
    pressed(instance, starSelector('beta-2')),
  )

  // Reopened, the starred model of the chosen provider comes first.
  await instance.typeToFocused(KEY.escape)
  await ctx.waitFor(
    'the picker to close',
    async () => !(await isShown(instance, '[data-testid="chat-model-picker"]')),
  )
  await openPicker(instance)
  await ctx.waitFor('the favorite to lead the list', async () => {
    const order = await rowOrder(instance)
    return order[0] === 'alpha-2' && order[1] === 'alpha-1'
  })
  ctx.step('favorites come first on reopening')

  // The Favorites view lists the stars in the order they were set, with the provider name.
  await instance.click('chat-model-rail-favorites')
  await ctx.waitFor('the Favorites view', async () => {
    const order = await rowOrder(instance)
    return order.length === 2 && order[0] === 'alpha-2' && order[1] === 'beta-2'
  })
  ctx.step('the Favorites view lists the stars in star order')

  // Unstarring in the Favorites view keeps the row, with an empty star, until the picker closes.
  await clickStar(instance, 'alpha-2')
  await ctx.waitFor('the star to be cleared', async () =>
    pressed(instance, starSelector('alpha-2')).then((on) => !on),
  )
  assert.deepEqual(await rowOrder(instance), ['alpha-2', 'beta-2'])
  ctx.step('an unstarred row stays until the picker closes')

  // Ctrl+2 chooses the model of the second row and closes the picker. The chord goes to the search
  // field, which holds the focus inside the picker (a click on a button may not move it).
  await instance.click('chat-model-search')
  await instance.typeToFocused(ctrl(2))
  await ctx.waitFor(
    'the picker to close on the shortcut',
    async () => !(await isShown(instance, '[data-testid="chat-model-picker"]')),
  )
  await ctx.waitFor('Beta Two to be the model in use', async () =>
    (await trigger(instance)).includes('Beta Two'),
  )
  ctx.step('Ctrl+2 chooses the second row and closes')

  // Ctrl+3 with fewer than three rows does nothing.
  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  await instance.click('chat-model-search')
  await instance.typeToFocused(ctrl(3))
  await new Promise((resolve) => setTimeout(resolve, 300))
  assert.ok(
    await isShown(instance, '[data-testid="chat-model-picker"]'),
    'a shortcut without a row closed the picker',
  )
  assert.ok((await trigger(instance)).includes('Beta Two'))
  ctx.step('Ctrl+3 without a third row does nothing')
})

/** The provider id behind a rail entry whose models include `modelPrefix`, read from the rail. */

// SC-005, FR-021: the picker is fully operable with the keyboard alone: open, search, move, choose, set a
// level, star a model and close, without a pointer.
scenario('chat-model-picker-keyboard', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const beta = await ctx.provider(undefined, { models: BETA_MODELS })
  const alpha = await ctx.provider(undefined, { models: ALPHA_MODELS })

  await createAndUnlock(instance, { name: 'e2e-model-keyboard' })
  await connectProvider(instance, beta, 'Beta')
  await connectProvider(instance, alpha, 'Alpha')
  await openChat(instance)

  // Move the focus to the trigger the way Tab would, then open the picker with Enter.
  await instance.waitForDisplayed('chat-settings-trigger')
  await instance.exec(
    `document.querySelector('[data-testid="chat-settings-trigger"]').focus()`,
  )
  await instance.typeToFocused(KEY.enter)
  await instance.waitForDisplayed('chat-model-picker')
  if (
    await instance.exec<boolean>(
      'return window.matchMedia("(pointer: coarse)").matches',
    )
  ) {
    await instance.click('chat-model-search')
  }
  await ctx.waitFor(
    'the search field to hold focus',
    async () => (await focusedTestId(instance)) === 'chat-model-search',
  )
  await ctx.waitFor('the stars to unlock', async () =>
    instance.exec<boolean>(
      `return document.querySelector(arguments[0])?.disabled === false`,
      [starSelector('alpha-1')],
    ),
  )
  ctx.step('Enter on the trigger opens the picker with the search focused')

  // Match the model name only. Searching for "beta two" also matches the Beta provider name and
  // therefore intentionally keeps both Beta models in their original order (spec 031 FR-004).
  await instance.typeToFocused('two')
  await ctx.waitFor('the list to follow the query', async () => {
    const order = await rowOrder(instance)
    return order.length > 0 && order[0] === 'beta-2'
  })
  await instance.typeToFocused(KEY.arrowDown)
  await ctx.waitFor(
    'a model row to hold focus',
    async () => (await focusedTestId(instance)) === 'chat-model-row',
  )
  await instance.typeToFocused(KEY.enter)
  await ctx.waitFor('Beta Two to be the model in use', async () =>
    (await trigger(instance)).includes('Beta Two'),
  )
  ctx.step('arrow keys and Enter choose a model')

  // Picking a model can remount the search field while its query remains. Start from it, then Tab
  // to Beta Two's own star (the query "two" also shows Alpha Two).
  await instance.exec(
    `document.querySelector('[data-testid="chat-model-search"]')?.focus()`,
  )
  await tabTo(instance, starSelector('beta-2'), 40)
  await instance.typeToFocused(' ')
  await ctx.waitFor('the star to be set', async () =>
    pressed(instance, starSelector('beta-2')),
  )
  ctx.step('Tab reaches the star and Space toggles it')

  // A model with levels: back to the search, then the same way to its level.
  await instance.exec(
    `document.querySelector('[data-testid="chat-model-search"]')?.focus()`,
  )
  // The chosen model leaves the previous query in place. Clear its three characters explicitly
  // before searching for Alpha One; this avoids depending on platform-specific Ctrl+A behavior.
  await instance.typeToFocused(KEY.backspace.repeat(3))
  await instance.typeToFocused('alpha one')
  await ctx.waitFor('Alpha One to lead the list', async () => {
    const order = await rowOrder(instance)
    return order[0] === 'alpha-1'
  })
  await instance.typeToFocused(KEY.arrowDown)
  await instance.typeToFocused(KEY.enter)
  await ctx.waitFor(
    'the levels of Alpha One',
    async () => (await panelState(instance)) === 'selectable',
  )
  await tabTo(instance, '[data-testid="chat-reasoning-option"][tabindex="0"]')
  await instance.typeToFocused(KEY.arrowDown)
  await ctx.waitFor(
    'the low reasoning option to hold focus',
    async () =>
      (await focusedTestId(instance)) === 'chat-reasoning-option' &&
      (await attribute(
        instance,
        '[data-testid="chat-reasoning-option"][data-value="low"]',
        'tabindex',
      )) === '0',
  )
  await instance.typeToFocused(KEY.enter)
  await ctx.waitFor('the level to be checked', async () => {
    const checked = await attribute(
      instance,
      '[data-testid="chat-reasoning-option"][data-value="low"]',
      'aria-checked',
    )
    return checked === 'true'
  })
  ctx.step('Tab reaches the reasoning group, then arrows and Enter set a level')

  await instance.typeToFocused(KEY.escape)
  await ctx.waitFor(
    'the picker to close',
    async () => !(await isShown(instance, '[data-testid="chat-model-picker"]')),
  )
  await ctx.waitFor(
    'the focus to return to the trigger',
    async () => (await focusedTestId(instance)) === 'chat-settings-trigger',
  )
  ctx.step('Escape closes and returns the focus')
})

const MANY_MODELS = Array.from({ length: 7 }, (_, i) => ({
  id: `many-${i + 1}`,
  displayName: `Many ${i + 1}`,
}))

// US3: five rows and "Show more"; a search shows every match with the provider name and no shortcuts.
scenario('chat-model-picker-limit', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  const many = await ctx.provider(undefined, { models: MANY_MODELS })

  await createAndUnlock(instance, { name: 'e2e-model-limit' })
  await connectProvider(instance, many, 'Bulk')
  await openChat(instance)

  await openPicker(instance)
  await instance.waitForDisplayed('chat-model-picker')
  await ctx.waitFor(
    'five rows',
    async () => (await rowOrder(instance)).length === 5,
  )
  await instance.waitForDisplayed('chat-model-show-more')
  const shortcuts = await instance.exec<string[]>(
    `return [...document.querySelectorAll('[data-testid="chat-model-row"]')].map((el) => el.getAttribute('data-shortcut') ?? '')`,
  )
  assert.deepEqual(shortcuts, ['1', '2', '3', '4', '5'])
  ctx.step('five rows, shortcuts 1 to 5 and "Show more"')

  await instance.click('chat-model-show-more')
  await ctx.waitFor(
    'every row',
    async () => (await rowOrder(instance)).length === 7,
  )
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-model-show-more"]')),
    '"Show more" stayed after showing everything',
  )
  ctx.step('"Show more" shows all rows')

  await instance.type('chat-model-search', 'many')
  await ctx.waitFor(
    'every match',
    async () => (await rowOrder(instance)).length === 7,
  )
  const searched = await instance.exec<
    { shortcut: string | null; provider: boolean }[]
  >(
    `return [...document.querySelectorAll('[data-testid="chat-model-row"]')].map((el) => ({ shortcut: el.getAttribute('data-shortcut'), provider: el.textContent.includes('Bulk') }))`,
  )
  assert.ok(
    searched.every((row) => row.shortcut === null),
    'a search result carries a shortcut',
  )
  assert.ok(
    searched.every((row) => row.provider),
    'a search result does not name its provider',
  )
  assert.ok(
    !(await isShown(instance, '[data-testid="chat-model-show-more"]')),
    '"Show more" shows beside search results',
  )
  ctx.step('search results show every match without shortcuts')
})
