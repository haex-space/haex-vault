import { scenario } from '../lib/scenario.ts'
import { connectProvider, unwrap } from '../lib/flows.ts'
import { showApp } from '../lib/sync-ui.ts'
import { isShown } from '../lib/settings.ts'
import { openPicker } from '../lib/model-picker.ts'

const FAVORITES_KEY = 'chat.model.favorites'
const STAR = '[data-testid="chat-model-star"]'

// Spec 120 US2 (SC-004, FR-016): the favorites are one vault preference, so a star set on one device
// of the vault shows on the other once the vault has synced, without any further step.
scenario('chat-model-picker-sync', { timeoutMs: 420_000 }, async (ctx) => {
  const provider = await ctx.provider()
  const g = await ctx.group({ users: { anna: ['laptop', 'phone'] } })
  const laptop = g.device('anna/laptop')
  const phone = g.device('anna/phone')
  const modelId = await connectProvider(laptop.page, provider)

  await showApp(laptop.page, 'system.chat')
  await laptop.page.waitForDisplayed('chat-input')
  await openPicker(laptop.page)
  await laptop.page.waitForDisplayed('chat-model-picker')
  await ctx.waitFor('the stars to unlock on the laptop', async () =>
    laptop.page.exec<boolean>(
      `return document.querySelector(arguments[0])?.disabled === false`,
      [STAR],
    ),
  )
  // The star is hidden until its row is hovered or focused, so the click goes to the element.
  await laptop.page.exec(`document.querySelector(arguments[0])?.click()`, [
    STAR,
  ])
  ctx.step('a model starred on the laptop')

  await ctx.waitFor(
    'the favorite to reach the phone',
    async () => {
      const stored = unwrap<string | null>(
        'get_pref',
        await phone.page.invoke('get_pref', {
          args: { scope: { kind: 'vault' }, key: FAVORITES_KEY },
        }),
      )
      return (
        stored !== null && (JSON.parse(stored) as string[]).includes(modelId)
      )
    },
    { timeoutMs: 40_000, fixed: true },
  )
  ctx.step('the stored favorites arrive on the phone')

  await showApp(phone.page, 'system.chat')
  await phone.page.waitForDisplayed('chat-input')
  await openPicker(phone.page)
  await phone.page.waitForDisplayed('chat-model-picker')
  await phone.page.click('chat-model-rail-favorites')
  await ctx.waitFor(
    'the starred model to show in the Favorites view of the phone',
    async () =>
      (await isShown(phone.page, STAR)) &&
      (await phone.page.exec<boolean>(
        `return document.querySelector(arguments[0])?.getAttribute('aria-pressed') === 'true'`,
        [STAR],
      )),
    { timeoutMs: 40_000, fixed: true },
  )
  ctx.step('the star shows on the other device')
})
