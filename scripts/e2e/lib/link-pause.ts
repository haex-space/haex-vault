// What the scenarios of spec 106 (a link that pauses and goes on) share: the vault of a scenario fits
// one page, so a debug build holds each page of the first exchange back (`HAEX_E2E_LINK_PAGE_DELAY_MS`,
// `link/page_delay.rs`). The new device waits for a page 84 s (`link/wire.rs`: 20 s and 64 s for the
// largest frame) and then counts the link as paused; the main device keeps running and its address
// stays valid, so the new device finds it again (a restarted main device has a new port, and a rig
// without an iroh-Relay has no other way to it).
import type { ScenarioContext } from './scenario-types.ts'
import type { Device, Group } from './group.ts'
import {
  linkProgress,
  linkTransferView,
  showLinkText,
  submitLinkForm,
} from './sync-ui.ts'

const VARIABLE = 'HAEX_E2E_LINK_PAGE_DELAY_MS'

/** How long the main device holds its first page back: longer than the 84 s the new device waits for it. */
export const PAGE_HOLD_MS = 90_000
/** How long the new device takes to say "paused" after it knew the size of the vault, with room. */
export const PAUSE_MS = 150_000
/** How long a link takes to go on and finish after the break (the new device tries again after 2, 5, 15 and then every 30 s). */
export const CONTINUE_MS = 150_000

/**
 * Makes the applications started from now on hold each page of a link transfer back `ms`
 * milliseconds; returns what puts the previous value back. A running application keeps the value it
 * started with, so the main device is started while this holds.
 */
export function holdPagesBack(ms: number): () => void {
  const before = process.env[VARIABLE]
  process.env[VARIABLE] = String(ms)
  return () => {
    if (before === undefined) Reflect.deleteProperty(process.env, VARIABLE)
    else process.env[VARIABLE] = before
  }
}

/**
 * A new device joins through the start page with the code the main device shows now, and the main
 * device agrees. Returns once the new device knows how big the vault is: from then on the link has a
 * record to continue from, and the main device holds the first page back.
 */
export async function joinUntilPlanned(
  ctx: ScenarioContext,
  g: Group,
  main: Device,
  name: string,
): Promise<Device> {
  const device = g.addDevice(main.user, name)
  await device.startUnopened()
  await submitLinkForm(device.page, {
    code: await showLinkText(main.page),
    deviceName: name,
    vaultName: device.vaultName,
    passphrase: device.passphrase,
  })
  await main.page.waitForDisplayed('link-confirm', 40_000)
  await main.page.click('link-confirm')
  await ctx.waitFor(
    `the new device ${name} to know the size of the vault`,
    async () => (await linkTransferView(device.page)).percent !== null,
    { timeoutMs: 40_000, fixed: true },
  )
  return device
}

/** Waits until the new device says its link is paused: the page it waits for does not come. */
export async function waitUntilPaused(
  ctx: ScenarioContext,
  device: Device,
): Promise<void> {
  await ctx.waitFor(
    `the new device ${device.name} to say the link is paused (the first page stays away)`,
    async () => (await linkProgress(device.page)) === 'paused',
    { timeoutMs: PAUSE_MS, fixed: true },
  )
}
