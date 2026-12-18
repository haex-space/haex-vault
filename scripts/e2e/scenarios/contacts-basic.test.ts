import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { reveal } from '../lib/appearance.ts'
import { contactHeaders, openContacts } from '../lib/contacts.ts'
import {
  clearHeaderSearch,
  headerControlReachable,
  headerRowWidth,
  inHeaderRow,
  markHeader,
  typeInHeaderSearch,
  waitForNarrowHeader,
} from '../lib/header.ts'
import { resizeAppWindow } from '../lib/settings.ts'

// Spec 051, US1 (quickstart `contacts-basic`): the address book on one device. A contact made in
// the editor with a phone number, an e-mail address and a custom value shows in the list; the
// search finds it by name and by the digits of its number and misses a word that is nowhere; a
// change of its number keeps the other values; deleting it asks first and removes it.
scenario('contacts-basic', {}, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'e2e-contacts' })
  await openContacts(instance)
  await instance.waitForDisplayed('contacts-self')
  ctx.step('opened')

  // Spec 093 (US2, SC-002, SC-003): the first row is the window's header. All three controls are in
  // its row at 760 px; at 360 px each is still reachable, in the row or in the overflow menu.
  const HOOKS = [
    'contacts-sidebar-toggle',
    'contacts-search',
    'contacts-add',
  ] as const
  for (const hook of HOOKS)
    assert.ok(await inHeaderRow(instance, hook), `${hook} is not in the header`)
  assert.equal(await inHeaderRow(instance, 'wm-header-overflow'), false)
  const wideSearch = await headerRowWidth(instance, 'contacts-search')
  assert.ok(wideSearch !== null, 'the search is not in the header row')
  const wideHeader = await markHeader(instance, 'contacts-search')
  await resizeAppWindow(instance, 'system.contacts', 360, 560)
  await waitForNarrowHeader(ctx, instance, wideHeader)
  for (const hook of HOOKS)
    assert.ok(
      await headerControlReachable(instance, hook),
      `${hook} is not reachable at 360 px`,
    )
  assert.ok(
    await inHeaderRow(instance, 'contacts-sidebar-toggle'),
    'the sidebar button left the row at 360 px',
  )
  await resizeAppWindow(instance, 'system.contacts', 760, 560)
  await ctx.waitFor(
    'the search back at its full width in the row',
    async () =>
      ((await headerRowWidth(instance, 'contacts-search')) ?? 0) >=
      wideSearch - 1,
  )
  ctx.step('header: controls in the row, reachable when narrow')

  // The sync with the phone lives in the app (place "Telefon-Abgleich"), reached from the sidebar,
  // and no longer in the settings category "Kontakte".
  await instance.click('contacts-sync-open')
  await instance.waitForDisplayed('contacts-sync')
  await instance.waitForDisplayed('contacts-phone-switch')
  await instance.click('contacts-back')
  await instance.waitForDisplayed('contacts-self')
  ctx.step('phone sync page in the app')

  // The editor starts with a phone and an e-mail row; a custom value is added from the menu.
  await instance.click('contacts-add')
  await instance.click('contacts-add-new')
  await instance.waitForDisplayed('contacts-editor')
  await instance.type('contacts-field-givenName', 'Anna')
  await instance.type('contacts-field-familyName', 'Beck')
  await instance.type(
    '[data-testid="contacts-editor-value-phone"] [data-testid="contacts-editor-value"]',
    '0170 123-45 67',
  )
  await instance.type(
    '[data-testid="contacts-editor-value-email"] [data-testid="contacts-editor-value"]',
    'anna@example.org',
  )
  await reveal(instance, 'contacts-editor-add-value')
  await instance.click('contacts-editor-add-value')
  await instance.click('contacts-editor-add-custom')
  await instance.type('contacts-editor-custom-name', 'Kundennummer')
  await instance.type(
    '[data-testid="contacts-editor-value-custom"] [data-testid="contacts-editor-value"]',
    '4711',
  )
  await instance.click('contacts-editor-save')
  // The first open of a contact loads its page on demand. WebKitWebDriver reports the truncated
  // heading as not displayed, so the scenario waits for the edit button and reads the name.
  await instance.waitForDisplayed('contacts-edit', 15_000)
  assert.equal(
    await instance.exec<string>(
      `return document.querySelector('[data-testid="contacts-entry-name"]')?.textContent?.trim() ?? ''`,
    ),
    'Anna Beck',
  )
  const [anna] = await contactHeaders(instance)
  assert.ok(anna, 'the contact exists')
  assert.equal(anna.name, 'Anna Beck')
  assert.deepEqual(anna.phones, ['0170 123-45 67'])
  assert.deepEqual(anna.emails, ['anna@example.org'])
  const stored = unwrap<{
    values: Array<{ id: string; kind: string; label: string; value: string }>
    origin: { kind: string; caller: string }
  }>(
    'contacts_get',
    await instance.invoke('contacts_get', { args: { id: anna.id } }),
  )
  assert.equal(stored.values.length, 3)
  assert.ok(
    stored.values.some(
      (v) => v.kind === 'custom' && v.label === 'custom:Kundennummer',
    ),
    JSON.stringify(stored.values),
  )
  assert.deepEqual(stored.origin, {
    ...stored.origin,
    kind: 'haex',
    caller: 'user',
  })
  ctx.step('created in the editor')

  // The search: by name, by bare digits of the number, and a word that is nowhere.
  await instance.click('contacts-back')
  await instance.waitForDisplayed(`contacts-row-${anna.id}`)
  await typeInHeaderSearch(instance, 'contacts-search', 'beck')
  await instance.waitForDisplayed(`contacts-row-${anna.id}`)
  await clearHeaderSearch(instance, 'contacts-search')
  await typeInHeaderSearch(instance, 'contacts-search', '01701234567')
  await instance.waitForDisplayed(`contacts-row-${anna.id}`)
  await clearHeaderSearch(instance, 'contacts-search')
  await typeInHeaderSearch(instance, 'contacts-search', 'zzz-nothing')
  await instance.waitForDisplayed('contacts-empty')
  await clearHeaderSearch(instance, 'contacts-search')
  ctx.step('searched')

  // A changed number keeps the other values.
  const phone = stored.values.find((v) => v.kind === 'phone')!
  unwrap(
    'contacts_update',
    await instance.invoke('contacts_update', {
      args: {
        id: anna.id,
        patch: {
          values: {
            upsert: [
              {
                id: phone.id,
                kind: 'phone',
                label: 'mobile',
                value: '0171 7654321',
              },
            ],
            remove: [],
          },
        },
      },
    }),
  )
  const changed = unwrap<{ values: Array<{ id: string; value: string }> }>(
    'contacts_get',
    await instance.invoke('contacts_get', { args: { id: anna.id } }),
  )
  assert.equal(changed.values.length, 3)
  assert.equal(
    changed.values.find((v) => v.id === phone.id)?.value,
    '0171 7654321',
  )
  ctx.step('changed one value')

  // Deleting asks first.
  await instance.click(`contacts-row-${anna.id}`)
  await instance.click('contacts-delete')
  await instance.click('contacts-delete-confirm')
  await instance.waitForDisplayed('contacts-self')
  assert.deepEqual(await contactHeaders(instance), [])
  ctx.step('deleted')
})
