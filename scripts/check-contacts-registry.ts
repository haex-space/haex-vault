// Part of `pnpm check:contacts` (spec 051, FR-015a): the places of the address book app. The sync
// with the phone is the place `/sync` of the app (it left the settings category "Kontakte"), and
// every place has a title in both languages that no stored value ends up in.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  CONTACTS_LOCATIONS,
  contactsLocationFor,
} from '../src/lib/contacts/registry.ts'

function message(locale: 'de' | 'en', key: string): unknown {
  const messages = JSON.parse(
    readFileSync(
      new URL(`../src/i18n/locales/${locale}.json`, import.meta.url),
      'utf8',
    ),
  )
  return key
    .split('.')
    .reduce((node, part) => (node as Record<string, unknown>)?.[part], messages)
}

test('the phone sync is a place of the app, reached by /sync', () => {
  const found = contactsLocationFor('/sync')
  assert.equal(found?.location.id, 'sync')
  assert.deepEqual(found?.params, {})
})

test('/sync does not swallow a contact and no contact path becomes /sync', () => {
  assert.equal(contactsLocationFor('/entry/sync')?.location.id, 'entry')
  assert.equal(contactsLocationFor('/group/sync')?.location.id, 'group')
  assert.equal(contactsLocationFor('/')?.location.id, 'list')
})

test('every place has a title and the sidebar entry to the sync has a label in both languages', () => {
  for (const locale of ['de', 'en'] as const) {
    for (const place of CONTACTS_LOCATIONS)
      assert.equal(
        typeof message(locale, place.titleKey),
        'string',
        `${locale}: ${place.titleKey}`,
      )
    for (const key of [
      'contacts.sidebar.sync',
      'contacts.sync.title',
      'contacts.sync.switch',
      'contacts.sync.state.last',
      'contacts.sync.issues.failed',
    ])
      assert.equal(typeof message(locale, key), 'string', `${locale}: ${key}`)
  }
})

test('the settings category no longer holds the phone sync, the app does', () => {
  const settings = readFileSync(
    new URL('../src/components/settings/ContactsView.vue', import.meta.url),
    'utf8',
  )
  assert.ok(!settings.includes('PhoneSetting'), 'the phone sync left settings')
  const app = readFileSync(
    new URL('../src/components/contacts/Sync.vue', import.meta.url),
    'utf8',
  )
  assert.ok(app.includes('contacts-phone-switch'), 'the switch is in the app')
})

test('the texts of the phone sync live under contacts.sync, not in the settings', () => {
  for (const locale of ['de', 'en'] as const)
    assert.equal(
      message(locale, 'settings.contacts.phone'),
      undefined,
      `${locale}: settings.contacts.phone is gone`,
    )
})
