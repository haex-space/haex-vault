import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { openStartPage } from '../lib/flows.ts'
import { addServer, exists, serverRows } from '../lib/sync-ui.ts'

// Spec 024, FR-008, FR-023: the link form on the start page takes the servers of a main device that
// uses its own. Only the ones added there are listed; the built-in ones are always in use and have no
// row, so nothing can be switched off. A main device with its own servers cannot tell a new
// installation about them, so this is the only place to name them there.
scenario('link-sheet-servers', {}, async (ctx) => {
  const instance = await ctx.startInstance()

  await openStartPage(instance)
  await instance.click('landing-link')
  await instance.click('link-manual')
  await instance.click('link-servers')
  await instance.waitForDisplayed('link-servers-nostr-input')
  assert.equal(await serverRows(instance, 'link-servers-nostr', 'default'), 0)
  assert.equal(await serverRows(instance, 'link-servers-nostr', 'added'), 0)
  assert.equal(
    await exists(instance, 'link-servers-nostr-none'),
    false,
    'an empty list says nothing: the description already says when servers are needed',
  )
  ctx.step(
    'the built-in Nostr servers have no row; the list starts empty and silent',
  )

  await addServer(instance, 'link-servers-nostr', 'wss://relay.example.org')
  await ctx.waitFor('the added server to be listed', async () => {
    return (
      (await serverRows(instance, 'link-servers-nostr', 'added', true)) === 1
    )
  })
  assert.equal(await serverRows(instance, 'link-servers-nostr', 'default'), 0)
  ctx.step('an added server is listed, the built-in ones stay out')

  await instance.click('link-servers-nostr-remove')
  await ctx.waitFor('the added server to be deleted', async () => {
    return (await serverRows(instance, 'link-servers-nostr', 'added')) === 0
  })
  ctx.step('deleting it leaves the list empty again')

  // The iroh-Relays the same way: a main device with its own ones has no other way to name them.
  assert.equal(await serverRows(instance, 'link-servers-iroh', 'default'), 0)
  await addServer(instance, 'link-servers-iroh', 'https://iroh.example.org')
  await ctx.waitFor('the added iroh-Relay to be listed', async () => {
    return (
      (await serverRows(instance, 'link-servers-iroh', 'added', true)) === 1
    )
  })
  assert.equal(await serverRows(instance, 'link-servers-iroh', 'default'), 0)
  ctx.step('the iroh-Relays are added the same way')
})
