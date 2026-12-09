import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { contactHeaders, openContacts } from '../lib/contacts.ts'
import { exists, openFederation } from '../lib/sync-ui.ts'

// Spec 024, user story 4 (M3 of its quickstart, FR-046, D26): both devices of a vault have the same
// public vault identity, the own contact shows it with a copy button (spec 060), and a linked device
// has no way to link or remove devices, while a main device has.
scenario('sync-identity', { timeoutMs: 240_000 }, async (ctx) => {
  const g = await ctx.group({ users: { anna: ['laptop', 'phone'] } })
  const laptop = g.device('anna/laptop')
  const phone = g.device('anna/phone')

  const onLaptop = (await laptop.identity()).npub
  assert.match(onLaptop, /^npub1[0-9a-z]+$/)
  assert.equal(
    (await phone.identity()).npub,
    onLaptop,
    'both devices have the same vault identity',
  )
  ctx.step('both have the same npub', onLaptop)

  await openContacts(laptop.page)
  const own = (await contactHeaders(laptop.page, true)).find((c) => c.isSelf)
  assert.ok(own, 'the own contact exists')
  await laptop.page.click(`contacts-row-${own.id}`)
  await laptop.page.waitForDisplayed('contacts-own-vault-npub', 15_000)
  assert.ok(
    (
      await laptop.page.exec<string>(
        `return document.querySelector('[data-testid="contacts-own-vault-npub"]').textContent`,
      )
    ).includes(onLaptop),
    'the own contact shows the vault address',
  )
  await laptop.page.waitForDisplayed('contacts-own-devices', 15_000)
  await laptop.page.waitForDisplayed('contacts-own-nostr-relays', 15_000)
  await laptop.page.click(
    '[data-testid="contacts-own-vault-npub"] [data-testid="contacts-copy"]',
  )
  // The copy button shows its check, and with it the name "kopiert", for a moment.
  await ctx.waitFor('the copy button to say it copied', () =>
    laptop.page.exec<boolean>(
      `return /kopiert$/.test(document.querySelector(arguments[0])?.getAttribute('aria-label') ?? '')`,
      ['[data-testid="contacts-own-vault-npub"] [data-testid="contacts-copy"]'],
    ),
  )
  ctx.step('own contact shows the address and copies it')

  // The editor of the own contact shows it too, read-only (spec 060 FR-005).
  await laptop.page.click('contacts-edit')
  await laptop.page.waitForDisplayed('contacts-editor-save', 15_000)
  assert.ok(
    (
      await laptop.page.exec<string>(
        `return document.querySelector('[data-testid="contacts-own-vault-npub"]')?.textContent ?? ''`,
      )
    ).includes(onLaptop),
    'the editor of the own contact shows the vault address',
  )
  await laptop.page.waitForDisplayed('contacts-own-devices', 15_000)
  await laptop.page.waitForDisplayed('contacts-own-nostr-relays', 15_000)
  ctx.step('own contact editor shows the vault, device and relay addresses')

  await openFederation(laptop.page)
  await openFederation(phone.page)
  assert.equal(await exists(laptop.page, 'settings-link-device'), true)
  assert.equal(await exists(phone.page, 'settings-link-device'), false)
  assert.equal(await exists(phone.page, 'settings-device-remove'), false)
  assert.equal(await exists(phone.page, 'settings-main-only'), true)
  assert.equal(await exists(laptop.page, 'settings-device-remove'), true)
  ctx.step('only the main device can link and remove')
})
