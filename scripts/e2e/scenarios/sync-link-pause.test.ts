import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import {
  CONTINUE_MS,
  holdPagesBack,
  joinUntilPlanned,
  PAGE_HOLD_MS,
  waitUntilPaused,
} from '../lib/link-pause.ts'
import { addThread, expectThreads } from '../lib/sync-flows.ts'
import {
  linkFinished,
  linkProgress,
  linkTransferView,
  openFederation,
  waitForLinkedVault,
  pausedLinkCount,
  pausedVaultNames,
} from '../lib/sync-ui.ts'

// Spec 106, user story 3 (quickstart "break the connection mid-transfer"): the link breaks while the
// vault goes over, both sides keep it, and it goes on by itself.
// The main device holds its first page back longer than the new device waits for it (the vault of a
// scenario fits one page, so the sheet of the new device knows the size, the record to go on from
// exists, but nothing is stored yet). The new device then counts the link as paused and tries again.
// Part one gives such a link up on the new device; part two lets the next one go on. A phone in
// standby is manual (T072), a restarted main device too (it has a new address, T079).
scenario('sync-link-pause', { timeoutMs: 600_000 }, async (ctx) => {
  const restore = holdPagesBack(PAGE_HOLD_MS)
  try {
    const g = await ctx.group({ users: { anna: ['laptop'] } })
    const laptop = g.device('anna/laptop')
    await addThread(laptop, 'vor dem Verknüpfen')
    await openFederation(laptop.page)

    // Part one: the link breaks, the new device cancels while it waits.
    const first = await joinUntilPlanned(ctx, g, laptop, 'phone-one')
    await waitUntilPaused(ctx, first)
    assert.ok(
      await first.page.exec<boolean>(
        `return document.querySelector('[data-testid="link-paused"]') !== null && document.querySelector('[data-testid="link-transfer-squirrel"]') === null`,
      ),
      'a paused link shows the paused text and no squirrel',
    )
    ctx.step('the link is paused on the new device')
    await first.page.click('link-paused-cancel')
    await ctx.waitFor(
      'the cancelled link to leave nothing on the new device',
      async () =>
        (await linkProgress(first.page)) !== 'paused' &&
        !(await pausedVaultNames(first.page)).includes(first.vaultName),
      { timeoutMs: 20_000, fixed: true },
    )
    ctx.step(
      'cancelled while paused: no paused vault is left on the new device',
    )
    await ctx.waitFor(
      'the main device to list the link the new device gave up as paused (it was not told)',
      async () => (await pausedLinkCount(laptop.page)) === 1,
      { timeoutMs: 90_000, fixed: true },
    )
    await laptop.page.click('link-paused-cancel')
    await ctx.waitFor(
      'the cancel on the main device to empty its list of paused links',
      async () => (await pausedLinkCount(laptop.page)) === 0,
      { timeoutMs: 20_000, fixed: true },
    )
    ctx.step('cancelled while paused on the main device: its list is empty')

    // Part two: a second new device is cut the same way and goes on by itself.
    const second = await joinUntilPlanned(ctx, g, laptop, 'phone-two')
    await waitUntilPaused(ctx, second)
    const seen = new Set<string>()
    await ctx.waitFor(
      'the second new device to go on by itself and finish',
      async () => {
        const state = await linkProgress(second.page)
        if (state !== null) seen.add(state)
        if (state === 'failed') {
          throw new Error(
            `the link ended in failure instead of going on (states seen: ${[...seen].join(' ')}; the squirrel ${(await linkTransferView(second.page)).squirrel ? 'shows' : 'does not show'})`,
          )
        }
        return await linkFinished(second.page)
      },
      { timeoutMs: CONTINUE_MS, fixed: true },
    )
    ctx.step(`gone on after the break, states seen: ${[...seen].join(' ')}`)
    await waitForLinkedVault(second.page)
    await expectThreads(
      ctx,
      second,
      ['vor dem Verknüpfen'],
      'the new device to hold the complete vault after the break',
    )
    assert.equal(
      await pausedLinkCount(laptop.page),
      0,
      'the main device lists no paused link after the link went on',
    )
  } finally {
    restore()
  }
})
