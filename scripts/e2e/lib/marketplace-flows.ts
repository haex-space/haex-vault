// What a scenario does in the marketplace app and asks the host about it (spec 069): opening the
// catalog, installing from a tile, reading the tiles, the catalog page and the marketplace rows.
import { unwrap } from './flows.ts'
import { resizeAppWindow } from './settings.ts'
import type { FlowInstance } from './flows.ts'

/** Opens the catalog from the launcher, fits its window into the virtual screen and waits for it. */
export async function openMarketplace(instance: FlowInstance): Promise<void> {
  await instance.click('open-launcher')
  await instance.click('[data-app-id="system.marketplace"]')
  await instance.waitForDisplayed('marketplace-app')
  await resizeAppWindow(instance, 'system.marketplace', 900, 600)
  await instance.waitForDisplayed('marketplace-search')
}

/** The text content of the element with this test id (empty when there is none). */
export async function textOf(
  instance: FlowInstance,
  hook: string,
): Promise<string> {
  return instance.exec<string>(
    `return document.querySelector('[data-testid="' + arguments[0] + '"]')?.textContent?.trim() ?? ''`,
    [hook],
  )
}

/** How many elements have a test id that starts with `prefix`, among the tiles (`li`). */
export async function tileCount(instance: FlowInstance): Promise<number> {
  return instance.exec<number>(
    `return document.querySelectorAll('li[data-testid^="marketplace-tile-"]').length`,
  )
}

/** The slugs of the shown tiles, in order. */
export async function tileSlugs(instance: FlowInstance): Promise<string[]> {
  return instance.exec<string[]>(
    `return [...document.querySelectorAll('li[data-testid^="marketplace-tile-"]')].map((li) => li.getAttribute('data-testid').replace('marketplace-tile-', ''))`,
  )
}

/** Whether an element with this test id is in the page and not disabled. */
export async function enabled(
  instance: FlowInstance,
  hook: string,
): Promise<boolean> {
  return instance.exec<boolean>(
    `const el = document.querySelector('[data-testid="' + arguments[0] + '"]'); return !!el && !el.disabled`,
    [hook],
  )
}

/** The preset's id, which the scenarios address tiles by. */
export const PRESET_ID = 'preset-public'

/** Installs `slug` from its tile as a user does: the button, the preview, the confirmation, and
 * waits until the tile says it is installed. */
export async function installFromCatalog(
  instance: FlowInstance,
  slug: string,
): Promise<void> {
  await instance.click(`marketplace-install-${PRESET_ID}-${slug}`)
  await instance.waitForDisplayed('extensions-install-dialog', 30_000)
  await instance.click('extensions-install-confirm')
  await instance.waitForDisplayed(
    `marketplace-installed-${PRESET_ID}-${slug}`,
    30_000,
  )
}

/** The names and versions of the installed extensions. */
export async function installedVersions(
  instance: FlowInstance,
): Promise<Record<string, string>> {
  const list = unwrap<Array<{ name: string; version?: string; state: string }>>(
    'extension_list',
    await instance.invoke('extension_list'),
  )
  return Object.fromEntries(
    list
      .filter((extension) => extension.state === 'installed')
      .map((extension) => [extension.name, extension.version ?? '']),
  )
}

interface ListedMarketplace {
  id: string
  name: string
  baseUrl: string
  enabled: boolean
  rank: number
  authType: string
  /** `none`, `present`, `missing` or `syncing`. */
  credentials: string
  credentialsItemId?: string
  credentialsEntry?: { id: string; title: string | null; owned: boolean }
}

/** The page of `marketplace_catalog`, as far as the scenarios read it. */
export interface CatalogPageView {
  entries: Array<{ slug: string; source: { id: string } }>
  sourceErrors: Array<{ sourceId: string; kind: string }>
}

const SUPERSEDED = 'marketplace_superseded'

/**
 * Asks the host for the catalog the way the app does. A newer `marketplace_catalog` call aborts
 * the one still running (contracts/commands.md), and the open catalog reloads by itself whenever
 * a marketplace changes, so a call made right after a toggle, a move or an edit can be the one
 * that is taken over: it answers `marketplace_superseded`. That is the contract at work, not a
 * failure, and the reload is a single call, so the question is asked again. The error names how
 * often the call was taken over, should it ever not settle.
 */
export async function catalogPage(
  instance: Pick<FlowInstance, 'invoke'>,
  query: Record<string, unknown> = { page: 1 },
  attempts = 5,
): Promise<CatalogPageView> {
  let superseded = 0
  for (;;) {
    const result = await instance.invoke('marketplace_catalog', { query })
    const reason =
      'ended' in result || result.ok
        ? undefined
        : (result.error as { reason?: unknown } | null)?.reason
    if (reason !== SUPERSEDED) {
      return unwrap<CatalogPageView>('marketplace_catalog', result)
    }
    superseded += 1
    if (superseded >= attempts) {
      throw new Error(
        `marketplace_catalog was taken over by a newer call ${superseded} times in a row (query ${JSON.stringify(query)}): something keeps asking for the catalog`,
      )
    }
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
}

/** The marketplaces of the vault as `marketplace_list` reports them. */
export async function marketplaces(
  instance: Pick<FlowInstance, 'invoke'>,
): Promise<ListedMarketplace[]> {
  return unwrap<ListedMarketplace[]>(
    'marketplace_list',
    await instance.invoke('marketplace_list'),
  )
}

/**
 * Points the preset row at `url` through the same command the settings form uses. The variable
 * of `pointPresetAt` reaches only a debug build started from this machine; a phone's app never
 * sees it, so the scenarios repoint the row the way a user would, which works on every platform.
 * A row that already holds `url` (or is not there) is left alone.
 */
export async function repointPreset(
  instance: FlowInstance,
  url: string,
): Promise<void> {
  const preset = (await marketplaces(instance)).find(
    (market) => market.id === PRESET_ID,
  )
  if (!preset || preset.baseUrl === url) return
  unwrap(
    'marketplace_save',
    await instance.invoke('marketplace_save', {
      input: {
        id: PRESET_ID,
        name: preset.name,
        baseUrl: url,
        authType: 'none',
      },
    }),
  )
}
