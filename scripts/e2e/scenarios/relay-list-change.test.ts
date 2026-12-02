import assert from 'node:assert/strict'
import { join } from 'node:path'
import { scenario } from '../lib/scenario.ts'
import type { Device } from '../lib/group.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { unwrap } from '../lib/flows.ts'
import { startIrohRelay } from '../lib/iroh-relay.ts'
import { onlyServers } from '../lib/sync-flows.ts'

// Spec 105 (relay-list resilience), user stories 1 and 2, SC-001 and SC-003 in part.
//
// A device that was offline while the Nostr-Relay list changed must still find the others: it never
// hears their presence, so the only way is to dial the device list's endpoint id through the iroh-Relays
// of the list. The setup makes that the only way on purpose:
//
// - the tablet is stopped, and the first iroh-Relay goes down, so the laptop's home relay moves to the
//   second one;
// - the laptop changes the Nostr-Relay list and restarts, so it has new direct ports and announces
//   itself on a Nostr-Relay the tablet does not listen on;
// - the tablet starts with its old lists: the address it stored for the laptop names the dead relay
//   and the old ports.
//
// The grace period of spec 105 is ended on the laptop before it restarts, or the laptop would keep
// announcing itself on the old Nostr-Relay and the tablet would hear it there.
//
// Without the second route the tablet cannot reach the laptop. The iroh list also holds ten entries,
// among them one that refuses at once and one that never answers (TEST-NET-1): neither may keep the
// tablet from connecting (user story 2). How long the connection takes is written into the timeline;
// the bound of SC-003 (not more than 2 s slower than without those entries) is checked by the
// measurements in specs/105-relay-list-resilience/evidence/ and in the real-device run, because the
// start of an application is too uneven to compare here.

/** Nothing listens on these ports: the connection is refused at once. */
const REFUSING = Array.from(
  { length: 7 },
  (_, index) => `http://127.0.0.1:${2 + index}`,
)
/** TEST-NET-1: no host answers, a connection waits for its timeout. */
const SILENT = 'https://192.0.2.1:7842'

interface Servers {
  nostrRelays: string[]
  irohRelays: string[]
  disabled: string[]
}

const serversOf = async (device: Device): Promise<Servers> =>
  unwrap<Servers>(
    'sync_servers_get',
    await device.page.invoke('sync_servers_get'),
  )

scenario('relay-list-change', { timeoutMs: 600_000 }, async (ctx) => {
  const group = await ctx.group({
    users: { anna: ['laptop', 'tablet'] },
    irohRelay: true,
  })
  const first = group.irohRelay
  assert.ok(first, 'the group has its own iroh-Relay')
  const second = await startIrohRelay({
    logFile: join(process.env.E2E_RUN_DIR ?? '.', ctx.name, 'iroh-relay-2.log'),
  })
  ctx.onTeardown(() => second.stop())
  const oldNostr = group.relay
  const newNostr = await ctx.nostrRelay()
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  await expectOnline(ctx, laptop, tablet, true)

  // Ten iroh-Relays: the two that work, one that never answers, seven that refuse.
  const irohList = [first.url, second.url, SILENT, ...REFUSING]
  assert.equal(irohList.length, 10)
  await laptop.setServers(
    await onlyServers(laptop.page, oldNostr.url, irohList),
  )
  await ctx.waitFor(
    'the tablet to hold the ten iroh-Relays',
    async () => (await serversOf(tablet)).irohRelays.length === irohList.length,
    { timeoutMs: 60_000, fixed: true },
  )
  ctx.step('both devices hold the lists')

  await tablet.stop()
  await first.stop()
  await laptop.setServers(
    await onlyServers(laptop.page, newNostr.url, irohList),
  )
  // The removed Nostr-Relay starts a grace period, and the laptop would still announce itself there.
  // This scenario is about the case where that period is over, so it ends here; the period itself is
  // `relay-list-grace`.
  await laptop.clearGrace()
  await laptop.restart()
  ctx.step(
    'the tablet is away, the first iroh-Relay is down and the laptop moved to a new Nostr-Relay',
  )

  const startedAt = Date.now()
  await tablet.start()
  await expectOnline(ctx, laptop, tablet, true, 60_000)
  ctx.step(
    'the tablet reached the laptop through the iroh list',
    `${Date.now() - startedAt} ms after its start`,
  )

  // The new list arrived through that connection and applies to the running tablet, no restart.
  await ctx.waitFor(
    'the tablet to hold the new Nostr-Relay list',
    async () => (await serversOf(tablet)).nostrRelays[0] === newNostr.url,
    { timeoutMs: 60_000, fixed: true },
  )
  ctx.step('the new list reached the tablet')
})
