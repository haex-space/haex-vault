import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { pointPresetAt, startMarketplace } from '../lib/marketplace.ts'
import {
  catalogPage,
  openMarketplace,
  repointPreset,
  textOf,
  tileCount,
  tileSlugs,
} from '../lib/marketplace-flows.ts'
import {
  headerControlReachable,
  headerRowWidth,
  closeHeaderSearch,
  inHeaderRow,
  markHeader,
  openHeaderSearch,
  typeInHeaderSearch,
  waitForNarrowHeader,
} from '../lib/header.ts'
import { resizeAppWindow } from '../lib/settings.ts'
import { errorToasts } from '../lib/toasts.ts'

interface Row {
  id: string
  name: string
  baseUrl: string
  enabled: boolean
}

const PRESET = 'preset-public'

// Spec 069, US1 (quickstart M1, M2, M3): the catalog app lists what the marketplace offers, one
// page at a time, every tile naming its marketplace; the search narrows it; the details open and
// go back; a marketplace that stops answering shows an error toast and the "Keine Verbindung"
// state, and "Erneut versuchen" brings the entries back. A vault gets the preset marketplace when
// it is created; the test marketplace takes its place through `HAEX_E2E_MARKETPLACE_URL`. The
// second marketplace next to an intact one is the scenario of the management part (spec 069 US4).
scenario('marketplace-catalog', { timeoutMs: 300_000 }, async (ctx) => {
  const market = await startMarketplace()
  ctx.onTeardown(() => market.close())
  const restore = pointPresetAt(market.url)
  ctx.onTeardown(restore)

  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-marketplace' })
  await repointPreset(instance, market.url)

  const rows = unwrap<Row[]>(
    'marketplace_list',
    await instance.invoke('marketplace_list'),
  )
  assert.deepEqual(
    rows.map((row) => [row.id, row.baseUrl, row.enabled]),
    [[PRESET, market.url, true]],
    'the new vault holds the preset, pointed at the test marketplace',
  )

  await openMarketplace(instance)
  await instance.waitForDisplayed(`marketplace-tile-${PRESET}-probe`)
  await instance.waitForDisplayed(`marketplace-tile-${PRESET}-agent-tools`)
  assert.equal(await tileCount(instance), 20)
  assert.match(
    await textOf(instance, `marketplace-tile-source-${PRESET}-probe`),
    /Haex Marketplace/,
  )
  ctx.step('both tiles show with their source')

  // Spec 093 (US4, SC-002): the row above the catalogue is the window's header. With one
  // marketplace on there is no choice of marketplace; the other three controls are in the row at
  // 900 px and still reachable at 360 px.
  const HOOKS = [
    'marketplace-search',
    'marketplace-category',
    'marketplace-refresh',
  ] as const
  for (const hook of HOOKS)
    assert.ok(await inHeaderRow(instance, hook), `${hook} is not in the header`)
  assert.equal(await inHeaderRow(instance, 'marketplace-source-filter'), false)
  const wideSearch = await headerRowWidth(instance, 'marketplace-search')
  assert.ok(wideSearch !== null, 'the search is not in the header row')
  const wideHeader = await markHeader(instance, 'marketplace-search')
  await resizeAppWindow(instance, 'system.marketplace', 360, 600)
  await waitForNarrowHeader(ctx, instance, wideHeader)
  for (const hook of HOOKS)
    assert.ok(
      await headerControlReachable(instance, hook),
      `${hook} is not reachable at 360 px`,
    )
  await resizeAppWindow(instance, 'system.marketplace', 900, 600)
  // The search is typed into below, so it has to be back in the row at its full width.
  await ctx.waitFor(
    'the search back in the row',
    async () =>
      ((await headerRowWidth(instance, 'marketplace-search')) ?? 0) >=
      wideSearch - 1,
  )
  ctx.step('header: controls in the row, reachable when narrow')

  // Paging: 26 entries make two pages; the second holds the rest.
  await instance.click('marketplace-page-next')
  await ctx.waitFor(
    'the second page',
    async () => (await tileCount(instance)) === 6,
  )
  assert.ok(
    (await tileSlugs(instance)).every((slug) =>
      slug.startsWith(`${PRESET}-filler-`),
    ),
  )
  await instance.click('marketplace-page-previous')
  await ctx.waitFor(
    'the first page again',
    async () => (await tileCount(instance)) === 20,
  )
  ctx.step('paging')

  // The search waits for a rest of the typing, then asks once and narrows the list.
  await typeInHeaderSearch(instance, 'marketplace-search', 'agent')
  await ctx.waitFor('the search result', async () => {
    const slugs = await tileSlugs(instance)
    return slugs.length === 1 && slugs[0] === `${PRESET}-agent-tools`
  })
  assert.ok(
    market.requests.some((request) => request.query.includes('search=agent')),
    'the marketplace was asked with the search text',
  )
  ctx.step('search narrows the catalog')

  // The category and the marketplace filter go through the same command the toolbar calls.
  const games = await catalogPage(instance, { page: 1, category: 'games' })
  assert.ok(games.entries.length > 0)
  assert.ok(games.entries.every((entry) => entry.slug.startsWith('filler-')))
  const other = await catalogPage(instance, {
    page: 1,
    sourceId: 'no-such-marketplace',
  })
  assert.equal(other.entries.length, 0)

  // A search still inside its debounce is committed before details navigation; "Zurück" returns
  // to that filtered catalog state. The header's search field holds typed text for a moment
  // before it tells the app; a real click on a tile takes the focus away first, which sends it
  // (spec 093), so the script does the same instead of clicking the tile while the field has focus.
  await openHeaderSearch(instance, 'marketplace-search')
  await instance.exec(`
    const input = document.querySelector('input[data-testid="marketplace-search-input"]');
    if (!input) throw new Error('marketplace search input not found');
    input.focus();
    input.value = 'agent-tools';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.blur();
    document.querySelector('li[data-testid="marketplace-tile-${PRESET}-agent-tools"] button')?.click();
  `)
  await instance.waitForDisplayed('marketplace-details')
  assert.match(
    await textOf(instance, 'marketplace-details-source'),
    /Haex Marketplace/,
  )
  await instance.waitForDisplayed('marketplace-version-1.0.0')
  await instance.click('marketplace-back')
  await instance.waitForDisplayed(`marketplace-tile-${PRESET}-agent-tools`)
  assert.equal(await tileCount(instance), 1, 'the pending search is applied')
  ctx.step('pending search, details and back')

  // Clear the search, then let the marketplace stop answering.
  // Escape empties the search (the header's search field); WebDriver refuses to send empty text.
  await typeInHeaderSearch(instance, 'marketplace-search', '\uE00C')
  await ctx.waitFor(
    'the whole catalog again',
    async () => (await tileCount(instance)) === 20,
  )
  // The open field lies over the top of the content, where the retry button is.
  await closeHeaderSearch(instance, 'marketplace-search')
  market.down = true
  await instance.click('marketplace-refresh')
  await ctx.waitFor(
    'the error toast of the marketplace',
    async () =>
      (await errorToasts(instance)).some((text) =>
        text.includes('Haex Marketplace'),
      ),
    { timeoutMs: 15_000 },
  )
  await instance.waitForDisplayed('marketplace-offline')
  assert.equal(await tileCount(instance), 0)
  ctx.step(
    'a marketplace that is down shows its error toast and the offline state',
  )

  market.down = false
  await instance.click('marketplace-source-retry')
  await instance.waitForDisplayed(`marketplace-tile-${PRESET}-probe`, 15_000)
  assert.equal(await tileCount(instance), 20)
  ctx.step('retry brings the entries back')
})
