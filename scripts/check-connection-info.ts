// Part of `pnpm check:link` (spec 106, user story 2): what the connection info of a device shows.
// Pure functions only, so a failing case names the input.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  connectionBlocks,
  type ConnectionEntryView,
} from '../src/lib/connectionInfo.ts'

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
