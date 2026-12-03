import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { irohRelay, waitForLists } from '../lib/relay-lists.ts'
import { onlyServers } from '../lib/sync-flows.ts'

// Spec 105 (relay-list resilience), edge case: three devices, one offline while the Nostr list changes
// and the first iroh-Relay goes down. The returning device finds either of the other two through the
// iroh list and receives the new Nostr list. The home relay of a device is not checked: nothing in the
// application reads it, the Rust tests of the follower and the home-relay watch cover the guard of R4.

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
