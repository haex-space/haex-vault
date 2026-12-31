import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import {
  fixture,
  inFrame,
  openFromLauncher,
  type BridgeAnswer,
  type InstalledExtension,
} from '../lib/extensions.ts'
import {
  WALL_CLOCK_MS,
  classOf,
  endedCalls,
  limitWallClock,
  ready,
  startCall,
} from '../lib/extension-backend.ts'
import { pointPresetAt, startMarketplace } from '../lib/marketplace.ts'
import {
  PRESET_ID,
  installFromCatalog,
  installedVersions,
  openMarketplace,
  repointPreset,
} from '../lib/marketplace-flows.ts'

// Spec 110, T057 part 3 (quickstart §4b step 3, research R16): an update from the marketplace while
// a backend call runs asks what to do with the call. "Cancel" installs nothing and the call goes
// on; "wait" installs the new version only after the call ended. "End now" is the same question's
// answer in `extension-backend-change`.

const NAME = 'backend-test'

scenario('extension-backend-update', { timeoutMs: 300_000 }, async (ctx) => {
  const market = await startMarketplace({
    extensions: [
      {
        slug: NAME,
        name: NAME,
        description: 'The test extension with a backend.',
        category: 'tools',
        downloads: 1,
        versions: [{ version: '1.0.0', file: fixture('e2e', NAME) }],
      },
    ],
  })
  ctx.onTeardown(() => market.close())
  ctx.onTeardown(pointPresetAt(market.url))

  const page = await ctx.startInstance()
  await createAndUnlock(page, { name: 'e2e-backend-update' })
  await repointPreset(page, market.url)
  await openMarketplace(page)
  await page.waitForDisplayed(`marketplace-install-${PRESET_ID}-${NAME}`)
  await installFromCatalog(page, NAME)
  market.extensions[0]!.versions.unshift({
    version: '1.1.0',
    file: fixture('e2e', 'backend-test-v2'),
  })
  await page.click('marketplace-refresh')
  await page.click(
    `[data-testid="marketplace-tile-${PRESET_ID}-${NAME}"] button`,
  )
  await page.waitForDisplayed(`marketplace-update-${PRESET_ID}-${NAME}`, 15_000)

  const backend = unwrap<Array<InstalledExtension & { name: string }>>(
    'extension_list',
    await page.invoke('extension_list'),
  ).find((extension) => extension.name === NAME)
  assert.ok(backend)
  await limitWallClock(page, backend)
  await openFromLauncher(page, backend)
  await ready(page, backend)
  const version = async () => (await installedVersions(page))[NAME]
  ctx.step('1.0.0 is open and 1.1.0 is offered')

  /** The update's preview open, then a call started, then the update confirmed. */
  const updateDuringCall = async () => {
    // The marketplace's window lies behind the extension's.
    await page.exec(
      `document.querySelector('[data-testid="' + arguments[0] + '"]').click()`,
      [`marketplace-update-${PRESET_ID}-${NAME}`],
    )
    await page.waitForDisplayed('extensions-install-dialog', 30_000)
    const startedAt = await startCall(page, backend)
    await page.click('extensions-install-confirm')
    await page.waitForDisplayed('extension-running-change', 10_000)
    return startedAt
  }

  await updateDuringCall()
  await page.click('extension-running-cancel')
  const answer = await ctx.waitFor(
    'the call to end by its wall clock',
    () =>
      inFrame<BridgeAnswer | null>(
        page,
        backend,
        `return window.callEnded ? window.callAnswer : null`,
      ),
    { timeoutMs: WALL_CLOCK_MS + 5_000 },
  )
  assert.ok(answer)
  assert.equal(classOf(answer), 'timeout', JSON.stringify(answer))
  assert.equal(await version(), '1.0.0', 'cancel installs nothing')
  await page.click('extensions-install-cancel')
  ctx.step('"cancel": still 1.0.0, the call ran to its own timeout')

  // Marks the open tab's document, to tell it from the one the update loads.
  await inFrame(page, backend, `window.beforeUpdate = true`)
  const startedAt = await updateDuringCall()
  await page.click('extension-running-wait')
  await page.waitForDisplayed('extension-running-end-now', 5_000)
  assert.equal(await version(), '1.0.0', 'not updated while it waits')
  await ctx.waitFor(
    'the update after the call',
    async () => (await version()) === '1.1.0',
    { timeoutMs: WALL_CLOCK_MS + 8_000 },
  )
  assert.ok(
    Date.now() - startedAt >= WALL_CLOCK_MS - 2_000,
    `updated only after the call ended, took ${Date.now() - startedAt} ms`,
  )
  // The answer went with the old document, so the log tells how the call ended.
  assert.deepEqual(await endedCalls(page, backend), {
    cancelled: 0,
    timeout: 2,
  })
  await ctx.waitFor(
    'the open tab to load the new version by itself',
    () =>
      inFrame<boolean>(
        page,
        backend,
        `return window.beforeUpdate === undefined && document.documentElement.dataset.probeReady === '1'`,
      ).catch(() => false),
    { timeoutMs: 20_000 },
  )
  ctx.step('"wait": 1.1.0 is installed after the call ran to its own end')
})
