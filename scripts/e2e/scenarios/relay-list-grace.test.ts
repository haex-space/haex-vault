import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { unwrap } from '../lib/flows.ts'
import { onlyServers } from '../lib/sync-flows.ts'
import type { Device } from '../lib/group.ts'

// Spec 105 (relay-list resilience), user story 3: a removed relay stays in use for a grace period and
// the period ends early once every other device runs on the new lists.
//
// The tablet is away while the laptop moves to a new Nostr-Relay. The tablet starts with its old list
// and listens only on the old relay. It finds the laptop only because the laptop keeps announcing
// itself there during the grace period. Once the tablet applied the new list it writes its marker, the
// laptop sees it and ends the period, and the record is gone.

interface Servers {
  nostrRelays: string[]
}

const serversOf = async (device: Device): Promise<Servers> =>
  unwrap<Servers>(
    'sync_servers_get',
    await device.page.invoke('sync_servers_get'),
  )

scenario('relay-list-grace', { timeoutMs: 600_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop', 'tablet'] } })
  const oldNostr = group.relay
  const newNostr = await ctx.nostrRelay()
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  await expectOnline(ctx, laptop, tablet, true)
  assert.equal(await laptop.grace(), null, 'no relay was removed yet')

  await tablet.stop()
  await laptop.setServers(await onlyServers(laptop.page, newNostr.url))
  assert.notEqual(
    await laptop.grace(),
    null,
    'removing the old Nostr-Relay starts a grace period while the tablet is listed',
  )
  await laptop.restart()
  ctx.step('the tablet is away and the laptop moved to a new Nostr-Relay')

  // The tablet starts on the old list; the laptop still announces itself on the old relay.
  await tablet.start()
  await expectOnline(ctx, laptop, tablet, true, 60_000)
  ctx.step('the tablet found the laptop on the old Nostr-Relay')

  await ctx.waitFor(
    'the tablet to hold the new Nostr-Relay list',
    async () => (await serversOf(tablet)).nostrRelays[0] === newNostr.url,
    { timeoutMs: 60_000, fixed: true },
  )
  assert.ok(oldNostr.url !== newNostr.url, 'the two relays differ')

  // The tablet's marker reaches the laptop, which then ends the period.
  await ctx.waitFor(
    'the laptop to end the grace period',
    async () => (await laptop.grace()) === null,
    { timeoutMs: 90_000, fixed: true },
  )
  ctx.step('every device runs on the new list, the grace period ended early')
})
