import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap } from '../lib/flows.ts'
import { expectOnline } from '../lib/group-expect.ts'
import { addThread, expectThreads } from '../lib/sync-flows.ts'
import {
  deviceRows,
  linkProgress,
  linkTransferView,
  readConnectionInfo,
  openFederation,
  openLinkedVault,
  showLinkText,
  submitLinkForm,
} from '../lib/sync-ui.ts'

// Spec 024, user story 5 (M1 of its quickstart, SC-009, SC-011): linking a new device the way a person
// does it. The main device shows a code in its window; the new installation is a second application
// process whose start page takes the link text of that code (which brings the test's servers), a device
// name, a vault name and a passphrase.
// The main device shows the new device's name and asks for the role, left at "no"; after "Verknüpfen"
// the new device opens the vault with all of its data, and both list it as a linked device, online. A
// device that is refused gets nothing and keeps no vault.
scenario('sync-link', { timeoutMs: 360_000 }, async (ctx) => {
  const g = await ctx.group({ users: { anna: ['laptop'] } })
  const laptop = g.device('anna/laptop')
  await addThread(laptop, 'vor dem Verknüpfen')
  await openFederation(laptop.page)

  const join = async (name: string) => {
    const device = g.addDevice('anna', name)
    await device.startUnopened()
    await submitLinkForm(device.page, {
      code: await showLinkText(laptop.page),
      deviceName: name,
      vaultName: device.vaultName,
      passphrase: device.passphrase,
    })
    return device
  }

  // A new device that is agreed to.
  const phone = await join('phone')
  await laptop.page.waitForDisplayed('link-confirm', 40_000)
  assert.ok(
    await laptop.page.exec<boolean>(
      `return document.body.textContent.includes('phone')`,
    ),
    'the main device shows the name of the new device',
  )
  assert.equal(
    await laptop.page.exec<boolean>(
      `return document.querySelector('[data-testid="link-role-linked"]').getAttribute('aria-checked') === 'true' && document.querySelector('[data-testid="link-role-main"]').getAttribute('aria-checked') === 'false'`,
    ),
    true,
    'the role question is answered "no" (a linked device) by default',
  )
  await laptop.page.click('link-confirm')
  // Spec 106, user story 1: the squirrel gnaws and the size shows while the vault goes over. The
  // vault of this test is small, so the transfer may be over before a sample catches it: what was
  // seen is reported in the step below, and only what must hold afterwards is asserted.
  const seen = {
    squirrel: false,
    sizes: new Set<string>(),
    pairs: [] as string[],
  }
  let consecutiveProgressMismatches = 0
  await ctx.waitFor(
    'the new device to get the vault',
    async () => {
      // The main device is read first: what it shows is what the new device stored by then, so
      // the new device's reading, taken a moment later, is never below it (spec 106 SC-007).
      const main = await linkTransferView(laptop.page)
      const view = await linkTransferView(phone.page)
      if (view.squirrel) seen.squirrel = true
      if (view.size) seen.sizes.add(view.size)
      if (main.percent !== null && view.percent !== null) {
        seen.pairs.push(`${main.percent}/${view.percent}`)
        consecutiveProgressMismatches =
          main.percent > view.percent ? consecutiveProgressMismatches + 1 : 0
        assert.ok(
          consecutiveProgressMismatches < 2,
          `the main device repeatedly shows ${main.percent} %, more than the new device's ${view.percent} %`,
        )
      } else {
        consecutiveProgressMismatches = 0
      }
      return (await linkProgress(phone.page)) === 'done'
    },
    { timeoutMs: 40_000, fixed: true },
  )
  for (const [name, device] of [
    ['new device', phone],
    ['main device', laptop],
  ] as const) {
    await ctx.waitFor(
      `the squirrel of the ${name} to be gone after the transfer`,
      async () => !(await linkTransferView(device.page)).squirrel,
      { timeoutMs: 20_000, fixed: true },
    )
  }
  ctx.step(
    `transfer shown: squirrel seen ${seen.squirrel}, sizes seen ${[...seen.sizes].join(' | ') || 'none (the vault is too small to catch)'}, percent main/new ${seen.pairs.join(' ') || 'none caught'}`,
  )
  await openLinkedVault(phone.page, phone.passphrase)
  await expectThreads(
    ctx,
    phone,
    ['vor dem Verknüpfen'],
    'the new device to show the data of the vault',
  )
  ctx.step('agreed to, the vault arrived with its data')

  await openFederation(phone.page)
  await openFederation(laptop.page)
  await expectOnline(ctx, laptop, phone, true)
  await expectOnline(ctx, phone, laptop, true)
  await ctx.waitFor(
    'both device lists to name both devices as such',
    async () => {
      const [mine, theirs] = [
        await deviceRows(laptop.page),
        await deviceRows(phone.page),
      ]
      return (
        mine.some(
          (row) => !row.current && row.role === 'linked' && row.online,
        ) &&
        theirs.some((row) => row.current && row.role === 'linked') &&
        theirs.some((row) => !row.current && row.role === 'main' && row.online)
      )
    },
    { timeoutMs: 40_000, fixed: true },
  )
  ctx.step('both list the new device as a linked device, online')

  // Spec 106, user story 2: the info of the device row says how the two are connected. Two Linux
  // devices of the rig are on one host, so the path is the local network (or, for a moment, a relay
  // while the direct one is found: the info follows it). An Android device is an emulator behind its
  // own network, so there the two reach each other over a relay or the internet and the info must
  // say how, not that the path is local.
  const platforms = await Promise.all(
    [laptop, phone].map(
      async (device) =>
        unwrap<{ platform: string }>(
          'platform_capabilities',
          await device.page.invoke('platform_capabilities'),
        ).platform,
    ),
  )
  const sameHost = platforms.every((platform) => platform !== 'android')
  const expected = sameHost ? [':local'] : [':local', ':relay', ':internet']
  for (const [name, device] of [
    ['main device', laptop],
    ['new device', phone],
  ] as const) {
    let seen: string[] = []
    try {
      await ctx.waitFor(
        `the connection info of the ${name} to say how the other device is reached (${expected.join(' ')})`,
        async () => {
          seen = (await readConnectionInfo(device.page)).map(
            (block) => `${block.purpose ?? 'none'}:${block.kind}`,
          )
          return seen.some((block) =>
            expected.some((suffix) => block.endsWith(suffix)),
          )
        },
        { timeoutMs: 40_000, fixed: true },
      )
    } catch (error) {
      throw new Error(
        `${(error as Error).message}; the info of the ${name} showed: ${seen.join(' ') || 'nothing'}`,
        { cause: error },
      )
    }
    ctx.step(`connection info of the ${name}: ${seen.join(' ')}`)
  }

  // A new device that is refused.
  const stranger = await join('stranger')
  await laptop.page.waitForDisplayed('link-reject', 40_000)
  await laptop.page.click('link-reject')
  await ctx.waitFor(
    'the refused device to hear it was refused',
    async () => (await linkProgress(stranger.page)) === 'failed',
    { timeoutMs: 40_000, fixed: true },
  )
  assert.deepEqual(
    unwrap<{ state: string; reason?: string }>(
      'link_join_status',
      await stranger.page.invoke('link_join_status'),
    ),
    { state: 'failed', reason: 'rejected' },
    'the stranger hears that the link was rejected',
  )
  assert.deepEqual(
    unwrap<unknown[]>(
      'list_instances',
      await stranger.page.invoke('list_instances'),
    ),
    [],
    'a refused device keeps no vault',
  )
  ctx.step('refused, nothing left on the new device')
})
