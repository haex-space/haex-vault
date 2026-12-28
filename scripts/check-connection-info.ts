// Part of `pnpm check:link` (spec 106, user story 2): what the connection info of a device shows.
// Pure functions only, so a failing case names the input.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  connectionBlocks,
  type ConnectionEntryView,
} from '../src/lib/connectionInfo.ts'
import {
  permissionMissing,
  permissionState,
} from '../src/lib/permissions/state.ts'

function entry(
  purpose: ConnectionEntryView['purpose'],
  path: ConnectionEntryView['path'],
): ConnectionEntryView {
  return { purpose, path }
}

test('no connection yet is one block of kind none, for no purpose', () => {
  assert.deepEqual(connectionBlocks([]), [{ purpose: null, kind: 'none' }])
})

test('one entry per purpose gives one block each, ordered link, sync, files, extensions', () => {
  const blocks = connectionBlocks([
    entry('extensions', { kind: 'internet' }),
    entry('files', { kind: 'local' }),
    entry('sync', { kind: 'local' }),
    entry('link', { kind: 'local' }),
  ])
  assert.deepEqual(
    blocks.map((block) => block.purpose),
    ['link', 'sync', 'files', 'extensions'],
  )
})

test('a relay entry keeps the host of the iroh-Relay', () => {
  assert.deepEqual(
    connectionBlocks([
      entry('sync', { kind: 'relay', host: 'relay.example.org' }),
    ]),
    [{ purpose: 'sync', kind: 'relay', host: 'relay.example.org' }],
  )
})

test('a path of a kind this build does not know is shown as none, never hidden', () => {
  assert.deepEqual(connectionBlocks([entry('sync', { kind: 'satellite' })]), [
    { purpose: 'sync', kind: 'none' },
  ])
})

test('local and internet carry no host', () => {
  const [local, internet] = connectionBlocks([
    entry('link', { kind: 'local' }),
    entry('sync', { kind: 'internet' }),
  ])
  assert.equal(local?.host, undefined)
  assert.equal(internet?.host, undefined)
})

test('a blocked local network is named at a relay path only', () => {
  const blocks = connectionBlocks(
    [
      entry('link', { kind: 'local' }),
      entry('sync', { kind: 'relay', host: 'relay.example.org' }),
      entry('files', { kind: 'internet' }),
    ],
    true,
  )
  assert.deepEqual(
    blocks.map((block) => block.localNetworkBlocked ?? false),
    [false, true, false],
  )
})

test('the local network counts as blocked in every state but allowed, unread and not there', () => {
  const cases = [
    [null, false],
    ['granted', false],
    ['unknown', false],
    ['undecided', true],
    ['refused', true],
    ['denied', true],
  ] as const
  for (const [state, expected] of cases) {
    const listed = state
      ? [
          { permission: 'camera', state: 'granted' } as const,
          { permission: 'localNetwork', state } as const,
        ]
      : [{ permission: 'camera', state: 'denied' } as const]
    assert.equal(
      permissionMissing(permissionState(listed, 'localNetwork')),
      expected,
      `localNetwork: ${state ?? 'not listed'}`,
    )
  }
})

test('the host of an iroh-Relay is shown without the dot of the DNS root', () => {
  const [block] = connectionBlocks([
    entry('link', { kind: 'relay', host: 'relay.example.org.' }),
  ])
  assert.equal(block?.host, 'relay.example.org')
})

test('without a connection nothing is said about the local network', () => {
  assert.deepEqual(connectionBlocks([], true), [
    { purpose: null, kind: 'none' },
  ])
})

test('the input is not changed', () => {
  const entries = [
    entry('files', { kind: 'local' }),
    entry('link', { kind: 'local' }),
  ]
  connectionBlocks(entries)
  assert.deepEqual(
    entries.map((e) => e.purpose),
    ['files', 'link'],
  )
})
