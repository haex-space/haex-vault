// `pnpm check:permissions` (spec 127): the list of the system's permissions, how it is grouped, and
// that the permissions page is offered only where the system has permissions to grant.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  hintPermissions,
  PERMISSION_FEATURES,
  permissionFeature,
  permissionSections,
  PERMISSIONS,
  recommendedToAsk,
} from '../src/lib/permissions/registry.ts'
import { locationFor, overviewRows } from '../src/lib/settings/registry.ts'
import { searchSettings } from '../src/lib/settings/search.ts'

type Entries = Parameters<typeof permissionSections>[0]

const ALL_UNDECIDED: Entries = PERMISSIONS.map((permission) => ({
  permission: permission.id,
  state: 'undecided',
}))

const shape = (sections: ReturnType<typeof permissionSections>) =>
  sections.map((section) => [
    section.id,
    section.rows.map((row) => row.description.id),
  ])

const locale = (language: 'de' | 'en') =>
  JSON.parse(
    readFileSync(
      new URL(`../src/i18n/locales/${language}.json`, import.meta.url),
      'utf8',
    ),
  ) as Record<string, unknown>

const textOf = (messages: Record<string, unknown>, key: string) =>
  key
    .split('.')
    .reduce<unknown>(
      (node, part) => (node as Record<string, unknown> | undefined)?.[part],
      messages,
    )

test('the permissions stand in the order and groups of the spec', () => {
  assert.deepEqual(shape(permissionSections(ALL_UNDECIDED)), [
    ['recommended', ['localNetwork', 'notifications', 'camera']],
    ['optional', ['allFiles', 'microphone', 'contacts']],
  ])
})

test('every name, reason and setting has its text in both languages', () => {
  for (const language of ['de', 'en'] as const) {
    const messages = locale(language)
    const keys = [
      ...PERMISSIONS.flatMap((p) => [p.nameKey, p.reasonKey]),
      ...Object.values(PERMISSION_FEATURES).map((f) => f.settingKey),
    ]
    for (const key of keys)
      assert.equal(typeof textOf(messages, key), 'string', `${language} ${key}`)
  }
})

test('an allowed one moves to the last group and the system has none it does not list', () => {
  assert.deepEqual(
    shape(
      permissionSections([
        { permission: 'camera', state: 'granted' },
        { permission: 'notifications', state: 'denied' },
      ]),
    ),
    [
      ['recommended', ['notifications']],
      ['granted', ['camera']],
    ],
  )
  assert.deepEqual(permissionSections([]), [])
})

test("a setting's missing permission stands on top, and in one group only", () => {
  assert.deepEqual(
    shape(permissionSections(ALL_UNDECIDED, 'contactsSync'))[0],
    ['needed', ['contacts']],
  )
  const ids = shape(permissionSections(ALL_UNDECIDED, 'contactsSync')).flatMap(
    ([, rows]) => rows,
  )
  assert.equal(ids.length, new Set(ids).size)
  assert.deepEqual(
    shape(
      permissionSections(
        [{ permission: 'contacts', state: 'granted' }],
        'contactsSync',
      ),
    ),
    [['granted', ['contacts']]],
  )
})

test('an unknown feature of the address adds no group', () => {
  assert.equal(permissionFeature('contactsSync'), 'contactsSync')
  for (const value of [undefined, '', 'nothing', 'toString'])
    assert.equal(permissionFeature(value), undefined, String(value))
})

test('"allow recommended" asks only for what the system would still ask about', () => {
  assert.deepEqual(
    recommendedToAsk([
      { permission: 'contacts', state: 'undecided' },
      { permission: 'camera', state: 'refused' },
      { permission: 'notifications', state: 'denied' },
      { permission: 'localNetwork', state: 'undecided' },
    ]),
    ['localNetwork', 'camera'],
  )
  assert.deepEqual(
    recommendedToAsk([
      { permission: 'localNetwork', state: 'granted' },
      { permission: 'camera', state: 'unknown' },
    ]),
    [],
  )
})

const german = locale('de')
const t = (key: string) => String(textOf(german, key))
const pathsFor = (query: string, systemPermissions: boolean) =>
  searchSettings(query, t, false, [], { systemPermissions }).map(
    (hit) => hit.path,
  )

test('the permissions page is a row and a search hit only where permissions exist', () => {
  const ids = (systemPermissions: boolean) =>
    overviewRows('general', { systemPermissions }).map((row) => row.id)
  assert.ok(ids(true).includes('general.permissions'))
  assert.ok(!ids(false).includes('general.permissions'))
  for (const query of ['Berechtigungen', 'Mikrofon', 'Lokales Netzwerk']) {
    assert.ok(pathsFor(query, true).includes('/general/permissions'), query)
    assert.ok(!pathsFor(query, false).includes('/general/permissions'), query)
  }
})

test('the address with a setting is the same page and never a hit of its own', () => {
  assert.equal(
    locationFor('/general/permissions/for/contactsSync')?.location.id,
    'general.permissions.for',
  )
  assert.ok(
    pathsFor('Berechtigungen', true).every((path) => !path.includes('/for/')),
  )
})

test('a hint names the missing permission, and nothing when it is granted or unread', () => {
  const state = (value: 'granted' | 'unknown' | 'denied'): Entries => [
    { permission: 'contacts', state: value },
  ]
  assert.deepEqual(hintPermissions(state('denied'), 'contactsSync', null), [
    'contacts',
  ])
  assert.deepEqual(hintPermissions(state('granted'), 'contactsSync', null), [])
  assert.deepEqual(hintPermissions(state('unknown'), 'contactsSync', null), [])
  // A system without the permission has nothing to hint at.
  assert.deepEqual(hintPermissions([], 'contactsSync', null), [])
})

test('a dismissed hint stays away, and a value that cannot be read does not dismiss it', () => {
  const denied: Entries = [{ permission: 'contacts', state: 'denied' }]
  const shown = (dismissed: string) =>
    hintPermissions(denied, 'contactsSync', dismissed)
  assert.deepEqual(shown('["contacts"]'), [])
  assert.deepEqual(shown('["camera"]'), ['contacts'])
  assert.deepEqual(shown('not json'), ['contacts'])
  assert.deepEqual(shown('"contacts"'), ['contacts'])
})

test('every feature says in both languages what does not work', () => {
  for (const language of ['de', 'en'] as const) {
    const messages = locale(language)
    for (const feature of Object.keys(PERMISSION_FEATURES))
      assert.ok(
        textOf(messages, `permissions.hint.effect.${feature}`),
        `${language}: ${feature}`,
      )
  }
})
