import assert from 'node:assert/strict'
import { join } from 'node:path'
import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import type { Device } from '../lib/group.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { unwrap } from '../lib/flows.ts'
import { startIrohRelay } from '../lib/iroh-relay.ts'
import { onlyServers } from '../lib/sync-flows.ts'

// Spec 105 (relay-list resilience), the cases of quickstart step 2 that `relay-list-change` and
// `relay-list-grace` do not cover:
//
// - `relay-list-change-iroh`: the iroh list alone is replaced, and the new list only overlaps the old
//   one (US1.1, SC-001; the shape of SC-002, once).
// - `relay-list-change-both`: both lists are replaced; the offline device finds the other through the
//   old relays that stay in use during the grace period (SC-001).
// - `relay-list-change-three`: three devices, one offline while the lists change; it finds either of
//   the others and receives the new list (edge case).
//
// What the rig does not check: ten runs per case (every run starts two applications, a case of ten runs
// would be a quarter of an hour), a device that stays away past the grace period (the rig has no clock
// to move) and the home relay of a device (nothing in the application reads it; the Rust tests of the
// follower and of the home-relay watch cover the guard of R4).

interface Servers {
  nostrRelays: string[]
  irohRelays: string[]
}

const serversOf = async (device: Device): Promise<Servers> =>
  unwrap<Servers>(
    'sync_servers_get',
    await device.page.invoke('sync_servers_get'),
  )

const same = (left: string[], right: string[]): boolean =>
  [...left].sort().join('\n') === [...right].sort().join('\n')

/** A local iroh-Relay that ends with the scenario. */
async function irohRelay(ctx: ScenarioContext, name: string) {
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
async function waitForLists(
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

scenario('relay-list-change-iroh', { timeoutMs: 600_000 }, async (ctx) => {
  const group = await ctx.group({
    users: { anna: ['laptop', 'tablet'] },
    irohRelay: true,
  })
  const first = group.irohRelay
  assert.ok(first, 'the group has its own iroh-Relay')
  const second = await irohRelay(ctx, 'second')
  const third = await irohRelay(ctx, 'third')
  const fourth = await irohRelay(ctx, 'fourth')
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  await expectOnline(ctx, laptop, tablet, true)

  // Both devices hold the list {first, second}.
  const oldList = [first.url, second.url]
  await laptop.setServers(
    await onlyServers(laptop.page, group.relay.url, oldList),
  )
  await waitForLists(ctx, tablet, { iroh: oldList })
  ctx.step('both devices hold the iroh list {first, second}')

  // The laptop replaces it by {second, third, fourth} while the tablet is away: the lists overlap in
  // one relay, and the first one is removed, which starts the grace period.
  await tablet.stop()
  const newList = [second.url, third.url, fourth.url]
  await laptop.setServers(
    await onlyServers(laptop.page, group.relay.url, newList),
  )
  assert.notEqual(
    await laptop.grace(),
    null,
    'removing an iroh-Relay starts a grace period while the tablet is listed',
  )
  await laptop.restart()
  ctx.step('the tablet is away and the laptop replaced the iroh list')

  const startedAt = Date.now()
  await tablet.start()
  await expectOnline(ctx, laptop, tablet, true, 60_000)
  ctx.step(
    'the tablet reached the laptop with its old iroh list',
    `${Date.now() - startedAt} ms after its start`,
  )
  await waitForLists(ctx, tablet, { iroh: newList })
  ctx.step('the new iroh list reached the tablet')
})

scenario('relay-list-change-both', { timeoutMs: 600_000 }, async (ctx) => {
  const group = await ctx.group({
    users: { anna: ['laptop', 'tablet'] },
    irohRelay: true,
  })
  const oldIroh = group.irohRelay
  assert.ok(oldIroh, 'the group has its own iroh-Relay')
  const newIroh = await irohRelay(ctx, 'new')
  const oldNostr = group.relay
  const newNostr = await ctx.nostrRelay()
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  await expectOnline(ctx, laptop, tablet, true)

  // Both old relays are removed and both keep running: the grace period keeps them in use, so the
  // laptop announces itself on the old Nostr-Relay and sits on the old iroh-Relay as its home relay.
  await tablet.stop()
  await laptop.setServers(
    await onlyServers(laptop.page, newNostr.url, [newIroh.url]),
  )
  assert.notEqual(
    await laptop.grace(),
    null,
    'removing both relays starts a grace period while the tablet is listed',
  )
  await laptop.restart()
  ctx.step('the tablet is away and the laptop replaced both lists')

  const startedAt = Date.now()
  await tablet.start()
  await expectOnline(ctx, laptop, tablet, true, 60_000)
  ctx.step(
    'the tablet reached the laptop through the old relays',
    `${Date.now() - startedAt} ms after its start`,
  )
  assert.ok(oldNostr.url !== newNostr.url, 'the Nostr-Relays differ')
  await waitForLists(ctx, tablet, {
    nostr: [newNostr.url],
    iroh: [newIroh.url],
  })
  await ctx.waitFor(
    'the laptop to end the grace period',
    async () => (await laptop.grace()) === null,
    { timeoutMs: 90_000, fixed: true },
  )
  ctx.step('both lists reached the tablet and the grace period ended')
})

scenario('relay-list-change-three', { timeoutMs: 900_000 }, async (ctx) => {
  const group = await ctx.group({
    users: { anna: ['laptop', 'tablet', 'desktop'] },
    irohRelay: true,
  })
  const first = group.irohRelay
  assert.ok(first, 'the group has its own iroh-Relay')
  const second = await irohRelay(ctx, 'second')
  const newNostr = await ctx.nostrRelay()
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  const desktop = group.device('anna/desktop')
  await expectOnline(ctx, laptop, tablet, true)
  await expectOnline(ctx, laptop, desktop, true)

  // The iroh list {first, second} is shared; then the first relay goes down for good.
  const irohList = [first.url, second.url]
  await laptop.setServers(
    await onlyServers(laptop.page, group.relay.url, irohList),
  )
  await waitForLists(ctx, tablet, { iroh: irohList })
  await waitForLists(ctx, desktop, { iroh: irohList })
  await desktop.stop()
  await first.stop()

  // The laptop moves to a new Nostr-Relay and the tablet follows by sync; the period is ended so that
  // neither announces itself on the old one (the isolation of `relay-list-change`). Both restart, so
  // that both sit on the second iroh-Relay with new ports.
  await laptop.setServers(
    await onlyServers(laptop.page, newNostr.url, irohList),
  )
  await laptop.clearGrace()
  await waitForLists(ctx, tablet, { nostr: [newNostr.url] })
  await ctx.waitFor(
    'the tablet to hold no grace record',
    async () => (await tablet.grace()) === null,
    { timeoutMs: 60_000, fixed: true },
  )
  await laptop.restart()
  await tablet.restart()
  ctx.step('the desktop is away; laptop and tablet moved to a new Nostr-Relay')

  // The desktop starts on the old Nostr-Relay and never hears either of them; either one is enough.
  await desktop.start()
  await ctx.waitFor(
    'the desktop to list the laptop or the tablet as online',
    async () =>
      (await desktop.deviceList()).some((row) => !row.isCurrent && row.online),
    { timeoutMs: 90_000, fixed: true },
  )
  ctx.step('the desktop found one of the two through the iroh list')
  await waitForLists(ctx, desktop, { nostr: [newNostr.url] })
  ctx.step('the new Nostr-Relay list reached the desktop')
})
