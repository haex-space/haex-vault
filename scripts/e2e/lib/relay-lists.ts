import { join } from 'node:path'
import type { ScenarioContext } from './scenario.ts'
import type { Device } from './group.ts'
import { unwrap } from './flows.ts'
import { startIrohRelay } from './iroh-relay.ts'

// Helpers of the relay-list scenarios of spec 105 (`relay-list-change-iroh`, `-both` and `-three`).

export interface Servers {
  nostrRelays: string[]
  irohRelays: string[]
}

export const serversOf = async (device: Device): Promise<Servers> =>
  unwrap<Servers>(
    'sync_servers_get',
    await device.page.invoke('sync_servers_get'),
  )

export const same = (left: string[], right: string[]): boolean =>
  [...left].sort().join('\n') === [...right].sort().join('\n')

/** A local iroh-Relay that ends with the scenario. */
export async function irohRelay(ctx: ScenarioContext, name: string) {
  const relay = await startIrohRelay({
    logFile: join(
      process.env.E2E_RUN_DIR ?? '.',
      ctx.name,
      `iroh-relay-${name}.log`,
    ),
  })
  ctx.onTeardown(() => relay.stop())
  return relay
}

/** Waits until `device` holds exactly these lists (`undefined` leaves a list unchecked). */
export async function waitForLists(
  ctx: ScenarioContext,
  device: Device,
  expected: { nostr?: string[]; iroh?: string[] },
): Promise<void> {
  await ctx.waitFor(
    `${device.address} to hold the new lists`,
    async () => {
      const held = await serversOf(device)
      return (
        (expected.nostr === undefined ||
          same(held.nostrRelays, expected.nostr)) &&
        (expected.iroh === undefined || same(held.irohRelays, expected.iroh))
      )
    },
    { timeoutMs: 60_000, fixed: true },
  )
}
