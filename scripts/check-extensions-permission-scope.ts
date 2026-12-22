// Part of `pnpm check:extensions`: which permission wildcards allow everything of their kind
// (src/lib/extensions/permissionScope.ts).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  everythingKey,
  hasTarget,
  isEveryAction,
  isUnencrypted,
  shownTarget,
  warnsFor,
} from '../src/lib/extensions/permissionScope.ts'

test('a target * allows everything of its kind', () => {
  assert.equal(everythingKey('filesystem', 'readWrite', '*'), 'filesystem')
  assert.equal(everythingKey('web', 'GET', '*'), 'web')
  assert.equal(everythingKey('mail', 'send', '*'), 'mail')
  assert.equal(everythingKey('passwords', 'read', '*'), 'passwords')
  assert.equal(everythingKey('shell', 'execute', '*'), 'shell')
  assert.equal(everythingKey('remoteStorage', 'read', '*'), 'remoteStorage')
  assert.equal(everythingKey('contacts', 'read', '*'), 'contacts')
})

test('proposing storages on any server reads differently from using every storage', () => {
  assert.equal(everythingKey('remoteStorage', 'add', '*'), 'remoteStorageAdd')
})

test('a narrow target or a pattern ending in * is not everything', () => {
  assert.equal(everythingKey('filesystem', 'read', '/home/a/docs/*'), null)
  assert.equal(everythingKey('web', '*', '*.example.org'), null)
  assert.equal(everythingKey('web', 'GET', 'https://example.org/*'), null)
  assert.equal(everythingKey('passwords', 'readWrite', 'haex-mail'), null)
  assert.equal(everythingKey('contacts', 'read', 'Arbeit'), null)
})

test('notifications, peers and database never count as everything', () => {
  assert.equal(everythingKey('notifications', 'show', '*'), null)
  assert.equal(everythingKey('peers', 'connect', '*'), null)
  assert.equal(hasTarget('peers'), false)
  assert.equal(everythingKey('database', 'read', '*'), null)
  assert.equal(hasTarget('notifications'), false)
  assert.equal(hasTarget('filesystem'), true)
})

test('only the web action * means every action', () => {
  assert.equal(isEveryAction('web', '*'), true)
  assert.equal(isEveryAction('web', 'GET'), false)
  assert.equal(isEveryAction('mail', '*'), false)
})

test('a wildcard, a program on this computer and a device in the network are warned about', () => {
  assert.equal(warnsFor('web', 'GET', '*'), true)
  assert.equal(warnsFor('web', '*', 'example.org'), true)
  assert.equal(warnsFor('shell', 'execute', '*'), true)
  assert.equal(
    warnsFor('web', 'connect', 'loopback+http://127.0.0.1:3773/*', 'loopback'),
    true,
  )
  assert.equal(
    warnsFor('web', 'connect', 'lan+https://nas.local/*', 'localNetwork'),
    true,
  )
})

test('a public target and a narrow one of another kind are not warned about', () => {
  assert.equal(warnsFor('web', 'GET', 'https://example.org/*', null), false)
  assert.equal(warnsFor('web', 'GET', 'https://example.org/*'), false)
  assert.equal(warnsFor('web', 'connect', 'example.org', undefined), false)
  assert.equal(warnsFor('filesystem', 'read', '/home/a/docs/*'), false)
})

test('the host says the class; a class on another kind warns of nothing', () => {
  assert.equal(warnsFor('filesystem', 'read', '/home/a', 'loopback'), false)
})

test('a web target is shown without its class marker and its any-port star', () => {
  assert.equal(
    shownTarget('loopback+http://127.0.0.1:*/*'),
    'http://127.0.0.1/*',
  )
  assert.equal(
    shownTarget('lan+https://nas.local:8443/*'),
    'https://nas.local:8443/*',
  )
  assert.equal(shownTarget('https://example.org/*'), 'https://example.org/*')
  assert.equal(shownTarget('*.example.org'), '*.example.org')
  assert.equal(
    shownTarget('loopback+http://127.0.0.1:3773/status:*'),
    'http://127.0.0.1:3773/status:*',
    'a :* ending the path is not the any-port marker',
  )
})

test('plain http, which is also what a ws target arrives as, is not encrypted', () => {
  assert.equal(isUnencrypted('loopback+http://127.0.0.1:3773/*'), true)
  assert.equal(isUnencrypted('http://192.168.1.5/'), true)
  assert.equal(isUnencrypted('lan+https://nas.local/*'), false)
  assert.equal(isUnencrypted('https://example.org/'), false)
})
