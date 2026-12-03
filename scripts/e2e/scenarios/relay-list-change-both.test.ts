import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { irohRelay, waitForLists } from '../lib/relay-lists.ts'
import { onlyServers } from '../lib/sync-flows.ts'

// Spec 105 (relay-list resilience), SC-001: both lists are replaced while the tablet is away. The old
// relays keep running, the grace period keeps them in use: the laptop announces itself on the old
// Nostr-Relay and sits on the old iroh-Relay, so the tablet finds it with its old lists. It then applies
// both lists and the laptop ends the period. Not checked here: a device that stays away past the
// period (the rig has no clock to move; the hint rule is `check:peers-lost`).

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
