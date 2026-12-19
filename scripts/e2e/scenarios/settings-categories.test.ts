import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock } from '../lib/flows.ts'
import { isShown, settingsLocation, waitForLocation } from '../lib/settings.ts'

const CATEGORIES = [
  'general',
  'ai',
  'storage',
  'contacts',
  'chat',
  'extensions',
  'federation',
]

// Spec 023-settings-app, quickstart S1–S3 and the launcher half of S13 (FR-001, FR-002, FR-005, FR-007,
// FR-016): the launcher has no federation app; the settings open on "Allgemein" with the toolbar, the
// sidebar in registry order and the category icon in the title row; every category shows its own
// content, the title row keeps its place and the tab keeps its name; every setting from before the
// spec is at most three clicks away.
scenario('settings-categories', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-settings-categories' })

  await instance.click('open-launcher')
  await instance.waitForDisplayed('[data-app-id="system.settings"]')
  const apps = await instance.exec<string[]>(
    'return [...document.querySelectorAll("[data-app-id]")].map((el) => el.dataset.appId)',
  )
  assert.ok(
    !apps.includes('system.federation'),
    `the launcher still offers the federation app: ${JSON.stringify(apps)}`,
  )
  await instance.click('[data-app-id="system.settings"]')
  await waitForLocation(instance, 'general')
  ctx.step('opened from the launcher')

  await instance.waitForDisplayed('settings-sidebar-toggle')
  await instance.waitForDisplayed('wm-header-q')
  await instance.waitForDisplayed('settings-category-icon')
  const sidebar = await instance.exec<{ ids: string[]; current: string[] }>(
    `const items = [...document.querySelectorAll('[data-testid^="settings-category-"]:not([data-testid="settings-category-icon"])')]
     return {
       ids: items.map((el) => el.dataset.testid.replace('settings-category-', '')),
       current: items.filter((el) => el.getAttribute('aria-current') === 'page').map((el) => el.dataset.testid),
     }`,
  )
  assert.deepEqual(sidebar.ids, CATEGORIES)
  const withoutIcon = await instance.exec<string[]>(
    `return [...document.querySelectorAll('[data-testid^="settings-category-"]:not([data-testid="settings-category-icon"])')]
       .filter((el) => !el.querySelector('svg'))
       .map((el) => el.dataset.testid)`,
  )
  assert.deepEqual(withoutIcon, [], 'category icons missing without network')
  assert.deepEqual(sidebar.current, ['settings-category-general'])
  // Spec 042: "Allgemein" is an overview of "Grundeinstellung" and "Erscheinungsbild".
  await instance.waitForDisplayed('settings-row-general.basic')
  await instance.waitForDisplayed('settings-row-general.appearance')
  await instance.click('settings-row-general.basic')
  await waitForLocation(instance, 'general.basic')
  await instance.waitForDisplayed('settings-alias')
  await instance.waitForDisplayed('session-restore-switch')
  ctx.step('S1 first category')

  const titleBox = () =>
    instance.exec<{ left: number; top: number; tab: string }>(
      `const rect = document.querySelector('[data-testid="settings-title"]').getBoundingClientRect()
       const frame = document.querySelector('[data-testid="settings-title"]').closest('[data-wm-window-id]')
       const frameRect = frame.getBoundingClientRect()
       return {
         left: Math.round(rect.left - frameRect.left),
         top: Math.round(rect.top - frameRect.top),
         tab: frame.getAttribute('aria-label'),
       }`,
    )

  // Compare sibling category pages. The first category fixture above is a nested settings page
  // with a back button, whose title row has a different height from a category page.
  await instance.click('settings-category-chat')
  await waitForLocation(instance, 'chat')
  const first = await titleBox()
  for (const id of CATEGORIES) {
    await instance.click(`settings-category-${id}`)
    await waitForLocation(instance, id)
    const box = await titleBox()
    assert.deepEqual(
      { left: box.left, top: box.top },
      { left: first.left, top: first.top },
      `the title moved on ${id}`,
    )
    assert.equal(box.tab, first.tab, `the tab title changed on ${id}`)
    assert.ok(
      await isShown(instance, '[data-testid="settings-category-icon"]'),
      `no category icon in the title row of ${id}`,
    )
  }
  ctx.step('S2 every category')

  // S3: every setting from before the spec, as (clicks from the settings, hook that shows it).
  const reach: Array<[string[], string, string | null]> = [
    [
      ['settings-category-general', 'settings-row-general.basic'],
      'general.basic',
      'settings-alias',
    ],
    [
      ['settings-category-general', 'settings-row-general.basic'],
      'general.basic',
      'session-restore-switch',
    ],
    [
      ['settings-category-general', 'settings-row-general.appearance'],
      'general.appearance',
      'settings-color-scheme',
    ],
    [['settings-category-ai', 'settings-row-ai.speech'], 'ai.speech', null],
    // Since spec 121 "Lokale Modelle" is a row of the providers page, no longer of the KI overview.
    [
      [
        'settings-category-ai',
        'settings-row-ai.providers',
        'provider-row-local',
      ],
      'ai.local',
      'settings-installed-empty',
    ],
    [
      [
        'settings-category-ai',
        'settings-row-ai.providers',
        'provider-row-local',
        'settings-row-ai.local.search',
      ],
      'ai.local.search',
      null,
    ],
    [
      ['settings-category-ai', 'settings-row-ai.providers'],
      'ai.providers',
      null,
    ],
    [
      ['settings-category-ai', 'settings-row-ai.profiles'],
      'ai.profiles',
      'agent-profiles',
    ],
  ]
  for (const [clicks, location, hook] of reach) {
    // The search for a model on Hugging Face sits one level below the local models, which are a
    // row of the providers page (spec 121): four clicks, the one place the budget of three is
    // exceeded on purpose.
    const budget = location === 'ai.local.search' ? 4 : 3
    assert.ok(
      clicks.length <= budget,
      `${location} needs ${clicks.length} clicks, the budget is ${budget}`,
    )
    for (const click of clicks) await instance.click(click)
    await waitForLocation(instance, location)
    if (hook) await instance.waitForDisplayed(hook)
  }
  assert.equal(await settingsLocation(instance), 'ai.profiles')
  ctx.step('S3 every setting within three clicks')
})
