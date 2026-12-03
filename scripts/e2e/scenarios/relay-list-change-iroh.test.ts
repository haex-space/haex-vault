import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { irohRelay, waitForLists } from '../lib/relay-lists.ts'
import { onlyServers } from '../lib/sync-flows.ts'

// Spec 105 (relay-list resilience), US1.1 and SC-001: the iroh list alone is replaced by one that only
// overlaps the old one, with one relay removed. The tablet is away; it starts with its old list, connects
// within 60 s and receives the new list. The overlap is the shape of SC-002, checked once: ten runs would
// start two applications each, a quarter of an hour on a shard; the second route is covered by the Rust
// dial tests and by `relay-list-change`.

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
