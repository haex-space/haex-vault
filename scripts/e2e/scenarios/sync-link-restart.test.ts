import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { holdPagesBack, joinUntilPlanned } from '../lib/link-pause.ts'
import { addThread, expectThreads } from '../lib/sync-flows.ts'
import {
  continuePausedVault,
  linkProgress,
  openFederation,
  openLinkedVault,
  pausedLinkCount,
  pausedVaultNames,
  showLinkText,
} from '../lib/sync-ui.ts'

/** The pages of the main device wait this long: time to cut the connection, less than the 20 s a read may sit idle. */
const PAGE_HOLD_MS = 12_000
const CONTINUE_MS = 150_000

// Spec 106, user story 3, FR-015 (quickstart M5 as far as a rig can): the link breaks, then the
// application of the new device ends. After it starts again, its start page lists the vault as
// "Linking paused"; with the vault's passphrase the link goes on and the vault ends complete. The main
// device lists the link as paused in between. A second new device is cut the same way and the main
// device gives that link up: a continue is then refused and removes the vault.
// The break is the main device's application being killed while it holds its first page back; only a
// link the new device saw break is marked to survive the end of its application (a transfer that is
// killed while it still runs is not: the vault is taken back at the next start).
scenario('sync-link-restart', { timeoutMs: 600_000 }, async (ctx) => {
  const restore = holdPagesBack(PAGE_HOLD_MS)
  try {
    const g = await ctx.group({ users: { anna: ['laptop'] } })
    const laptop = g.device('anna/laptop')
    await addThread(laptop, 'vor dem Verknüpfen')
    await openFederation(laptop.page)

    const first = await joinUntilPlanned(ctx, g, laptop, 'phone-one')
    await laptop.kill()
    await ctx.waitFor(
      'the new device to say the link is paused after the main device went away',
      async () => (await linkProgress(first.page)) === 'paused',
      { timeoutMs: 60_000, fixed: true },
    )
    await first.kill()
    await laptop.start()
    await showLinkText(laptop.page)
    await ctx.waitFor(
      'the main device to list the link as paused',
      async () => (await pausedLinkCount(laptop.page)) === 1,
      { timeoutMs: 60_000, fixed: true },
    )
    ctx.step(
      'both applications ended; the main device lists the link as paused',
    )

    await first.startUnopened()
    await ctx.waitFor(
      'the start page of the new device to list its vault as "Linking paused"',
      async () =>
        (await pausedVaultNames(first.page)).includes(first.vaultName),
      { timeoutMs: 30_000, fixed: true },
    )
    await continuePausedVault(first.page, first.vaultName, first.passphrase)
    await ctx.waitFor(
      'the link to go on after the restart and finish',
      async () => {
        const state = await linkProgress(first.page)
        if (state === 'failed')
          throw new Error(
            'the link failed after the restart instead of going on',
          )
        return state === 'done'
      },
      { timeoutMs: CONTINUE_MS, fixed: true },
    )
    await openLinkedVault(first.page, first.passphrase)
    await expectThreads(
      ctx,
      first,
      ['vor dem Verknüpfen'],
      'the new device to hold the complete vault after the restart',
    )
    assert.equal(
      await pausedLinkCount(laptop.page),
      0,
      'the main device lists no paused link once the link went on',
    )
    ctx.step(
      'restarted while paused, continued with the passphrase, vault complete',
    )

    // The main device gives a paused link up: a new device that comes back is refused.
    const second = await joinUntilPlanned(ctx, g, laptop, 'phone-two')
    await laptop.kill()
    await ctx.waitFor(
      'the second new device to say the link is paused',
      async () => (await linkProgress(second.page)) === 'paused',
      { timeoutMs: 60_000, fixed: true },
    )
    await second.kill()
    await laptop.start()
    await showLinkText(laptop.page)
    await ctx.waitFor(
      'the main device to list the second link as paused',
      async () => (await pausedLinkCount(laptop.page)) === 1,
      { timeoutMs: 60_000, fixed: true },
    )
    await laptop.page.click('link-paused-cancel')
    await ctx.waitFor(
      'the main device to have given the link up',
      async () => (await pausedLinkCount(laptop.page)) === 0,
      { timeoutMs: 20_000, fixed: true },
    )
    await second.startUnopened()
    await ctx.waitFor(
      'the start page of the second new device to list its vault',
      async () =>
        (await pausedVaultNames(second.page)).includes(second.vaultName),
      { timeoutMs: 30_000, fixed: true },
    )
    await continuePausedVault(second.page, second.vaultName, second.passphrase)
    await ctx.waitFor(
      'the link the main device gave up to end as one that cannot be continued',
      async () => (await linkProgress(second.page)) === 'failed',
      { timeoutMs: CONTINUE_MS, fixed: true },
    )
    ctx.step('a link the main device gave up is refused on the new device')
  } finally {
    restore()
  }
})
