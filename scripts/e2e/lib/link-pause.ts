// What the scenarios of spec 106 (a link that pauses and goes on) share: the vault of a scenario fits
// one page, so a debug build holds each page of the main device back (`HAEX_E2E_LINK_PAGE_DELAY_MS`,
// `link/page_delay.rs`) and the scenario cuts the connection by killing one of the two applications
// while the transfer waits for its first page.
import type { ScenarioContext } from './scenario-types.ts'
import type { Device, Group } from './group.ts'
import { linkTransferView, showLinkText, submitLinkForm } from './sync-ui.ts'

const VARIABLE = 'HAEX_E2E_LINK_PAGE_DELAY_MS'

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
