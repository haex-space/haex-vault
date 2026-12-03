import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { unwrap } from '../lib/flows.ts'
import { onlyServers } from '../lib/sync-flows.ts'
import { openSettings, waitForLocation } from '../lib/settings.ts'

// Spec 105 (relay-list resilience), user story 3 (FR-004): a relay the person removed shows in the
// server settings as being phased out, with an end-now button, and ending it takes the row away.
//
// The laptop removes its only Nostr-Relay while the tablet is listed. The settings show the old
// relay in the section "phasing out"; pressing its button ends the grace period at once. That every
// device ends the period without a person acting, once all run on the new list, is `relay-list-grace`.
// What is not checked here: that no device keeps a connection to the ended relay (T035 asks for the
// count on the relay's side; `iroh-relay` writes none the rig can read without its metrics).

interface Grace {
  endsAtMs: number
  nostrRelays: string[]
  irohRelays: string[]
}

scenario('relay-list-phase-out', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop', 'tablet'] } })
  const oldNostr = group.relay
  const newNostr = await ctx.nostrRelay()
  const laptop = group.device('anna/laptop')
  const tablet = group.device('anna/tablet')
  await expectOnline(ctx, laptop, tablet, true)
  // Keep the grace record live until this scenario ends it manually. If the tablet applies the
  // replacement list first, the automatic applied-marker rule ends grace before the assertions.
  await tablet.stop()

  await openSettings(laptop.page)
  await laptop.page.click('settings-category-federation')
  await waitForLocation(laptop.page, 'federation')
  assert.equal(
    await laptop.page.exec<number>(
      `return document.querySelectorAll('[data-testid="settings-servers-nostrRelays-phasing-out"]').length`,
    ),
    0,
    'nothing is phased out before a relay is removed',
  )

  // The iroh-Relays stay as the group has them (the phone rig has one): only the Nostr-Relay is removed,
  // so only it is phased out and ending it leaves no record.
  await laptop.setServers(
    await onlyServers(laptop.page, newNostr.url, group.deps.irohRelays),
  )
  await laptop.page.waitForDisplayed(
    'settings-servers-nostrRelays-phasing-out',
    30_000,
  )
  const row = await laptop.page.exec<string>(
    `return document.querySelector('[data-testid="settings-servers-nostrRelays-phasing-out"]').textContent`,
  )
  assert.ok(row.includes(oldNostr.url), `the old relay is named: ${row}`)
  const grace = unwrap<Grace | null>(
    'sync_servers_grace_get',
    await laptop.page.invoke('sync_servers_grace_get'),
  )
  assert.deepEqual(grace?.nostrRelays, [oldNostr.url])
  assert.ok(
    (grace?.endsAtMs ?? 0) > Date.now(),
    'the period ends in the future',
  )
  ctx.step('the removed Nostr-Relay shows as being phased out')

  await laptop.page.click('settings-servers-nostrRelays-phasing-out-end')
  await ctx.waitFor(
    'the phasing-out row to disappear',
    async () =>
      (await laptop.page.exec<number>(
        `return document.querySelectorAll('[data-testid="settings-servers-nostrRelays-phasing-out"]').length`,
      )) === 0,
    { timeoutMs: 30_000, fixed: true },
  )
  assert.equal(
    unwrap<Grace | null>(
      'sync_servers_grace_get',
      await laptop.page.invoke('sync_servers_grace_get'),
    ),
    null,
    'the record is gone',
  )
  assert.equal(await laptop.grace(), null, 'nothing is stored any more')
  ctx.step('ending it took the row and the record away')
})
