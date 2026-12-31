// `pnpm check:provider-rows` (spec 121): what a provider row and the header of a provider's view
// say, and in which order the rows come. The pure module is loaded with Node type stripping.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import type { CliToolStatusLike } from '../src/lib/cli-tools.ts'
import {
  endpointState,
  lineText,
  providerListEntries,
  vendorState,
  type Msg,
  type VendorFacts,
} from '../src/lib/providers/rowState.ts'
import { addableVendors } from '../src/lib/providers/addChoices.ts'
import {
  accountName,
  rememberAccountNames,
} from '../src/lib/providers/accountNames.ts'
import { signInEnd } from '../src/lib/providers/signInEnd.ts'

function status(overrides: Partial<CliToolStatusLike> = {}): CliToolStatusLike {
  return {
    state: 'installed',
    reason: null,
    isolation: 'best_effort',
    installedVersion: '2.1.311',
    previousVersion: null,
    rating: 'tested',
    newestKnownVersion: '2.1.311',
    newestKnownRating: 'tested',
    blockedReason: null,
    newestBlockedReason: null,
    checkedAt: null,
    checksUpdates: true,
    latestListedVersion: '2.1.311',
    downloadBytes: 293_776_752,
    unpackedBytes: 497_000_000,
    ...overrides,
  }
}

/** A readable form of a piece, so a failing assertion names what the line said. */
function render(msg: Msg): string {
  if ('text' in msg) return msg.text
  if (msg.count !== undefined) return `${msg.key}#${msg.count}`
  const params = msg.params
    ? `(${Object.entries(msg.params)
        .map(([k, v]) => `${k}=${v}`)
        .join(',')})`
    : ''
  return `${msg.key}${params}`
}

function line(facts: VendorFacts): string {
  return lineText(vendorState(facts), render)
}

const base = { connected: false, connecting: false }

test('a tool that is not installed says so with the size of the download', () => {
  const facts = {
    ...base,
    status: status({ state: 'not_installed', installedVersion: null }),
  }
  assert.equal(
    line(facts),
    'settings.cliTools.line.notInstalledSize(download=294 MB,disk=497 MB)',
  )
  assert.equal(vendorState(facts).tone, 'neutral')
})

test('without a known size the line names no size', () => {
  const facts = {
    ...base,
    status: status({
      state: 'not_installed',
      installedVersion: null,
      downloadBytes: null,
      unpackedBytes: null,
    }),
  }
  assert.equal(line(facts), 'settings.cliTools.line.notInstalled')
})

test('an installed tool that is not signed in is a warning with its version first', () => {
  const state = vendorState({ ...base, status: status() })
  assert.equal(
    lineText(state, render),
    'settings.cliTools.line.version(version=2.1.311) · settings.cliDelegate.notConnected',
  )
  assert.equal(state.tone, 'warning')
  assert.equal(state.tail?.success, false)
})

test('a connected tool is ready and its tail is a success', () => {
  const state = vendorState({ ...base, connected: true, status: status() })
  assert.equal(state.tone, 'ready')
  assert.deepEqual(state.tail, {
    msg: { key: 'settings.cliDelegate.connected' },
    success: true,
  })
})

test('a running sign-in is neutral and says it is connecting', () => {
  const state = vendorState({ ...base, connecting: true, status: status() })
  assert.equal(state.tone, 'neutral')
  assert.equal(
    state.tail?.msg && render(state.tail.msg),
    'settings.cliDelegate.connecting',
  )
})

test('an install in progress shows the phase, the percentage and the speed', () => {
  const state = vendorState({
    ...base,
    status: status({ state: 'installing', installedVersion: null }),
    progress: {
      phase: 'downloading',
      bytesDone: 50_000_000,
      bytesTotal: 100_000_000,
    },
    speedText: '8.3 MB/s',
  })
  assert.equal(
    lineText(state, render),
    'settings.cliTools.phase.downloading · settings.cliTools.downloadProgress(percent=50,done=50 MB,total=100 MB) · 8.3 MB/s',
  )
  assert.equal(state.tone, 'neutral')
  assert.equal(state.tail, null)
})

test('an install without a known size shows only the phase', () => {
  const state = vendorState({
    ...base,
    status: status({ state: 'installing', installedVersion: null }),
    progress: { phase: 'verifying', bytesDone: 0, bytesTotal: 0 },
  })
  assert.equal(lineText(state, render), 'settings.cliTools.phase.verifying')
})

test('an update in progress keeps the version in use and the sign-in tail', () => {
  const state = vendorState({
    ...base,
    connected: true,
    status: status({ state: 'installing' }),
    progress: { phase: 'unpacking', bytesDone: 0, bytesTotal: 0 },
  })
  assert.equal(state.tail, null)
  assert.equal(state.lead.length, 1)
})

test('an update on offer sets the mark and a note, and keeps the tone ready', () => {
  const state = vendorState({
    ...base,
    connected: true,
    status: status({
      state: 'update_available',
      latestListedVersion: '2.1.320',
      newestKnownVersion: '2.1.320',
    }),
  })
  assert.equal(state.updateMark, true)
  assert.deepEqual(state.notes.map(render), [
    'settings.cliTools.updateAvailable(version=2.1.320)',
  ])
  assert.equal(state.tone, 'ready')
})

test('an update that has not finished a request offers the way back and no mark', () => {
  const state = vendorState({
    ...base,
    connected: true,
    status: status({ state: 'update_available', previousVersion: '2.1.300' }),
  })
  assert.equal(state.updateMark, false)
  assert.deepEqual(state.notes.map(render), [
    'settings.cliTools.unconfirmed(previous=2.1.300)',
  ])
})

test('the rating of the version in use is noted; one that is not started is an error', () => {
  const facts = { ...base, connected: true }
  const old = vendorState({
    ...facts,
    status: status({ rating: 'below_minimum' }),
  })
  assert.deepEqual(old.notes.map(render), ['settings.cliTools.belowMinimum'])
  assert.equal(old.tone, 'error')
  const untested = vendorState({
    ...facts,
    status: status({ rating: 'untested' }),
  })
  assert.deepEqual(untested.notes.map(render), ['settings.cliTools.untested'])
  assert.equal(untested.tone, 'ready')
})

test('a newer version that is not tested is marked as such, a blocked one says why', () => {
  const untested = vendorState({
    ...base,
    status: status({
      state: 'update_available',
      newestKnownVersion: '2.1.330',
      newestKnownRating: 'untested',
    }),
  })
  assert.equal(untested.updateUntested, true)
  assert.deepEqual(untested.notes.map(render), [
    'settings.cliTools.updateAvailableUntested(version=2.1.330)',
  ])
  const blocked = vendorState({
    ...base,
    status: status({
      newestKnownVersion: '2.1.330',
      newestKnownRating: 'blocked',
      newestBlockedReason: 'asks nothing',
    }),
  })
  assert.equal(blocked.updateMark, false)
  assert.deepEqual(blocked.notes.map(render), [
    'settings.cliTools.newerBlocked(version=2.1.330,reason=asks nothing)',
  ])
})

test('a blocked newer version says why also while nothing is installed', () => {
  const state = vendorState({
    ...base,
    status: status({
      state: 'not_installed',
      installedVersion: null,
      rating: null,
      newestKnownVersion: '2.1.330',
      newestKnownRating: 'blocked',
      newestBlockedReason: 'asks nothing',
    }),
  })
  assert.deepEqual(state.notes.map(render), [
    'settings.cliTools.newerBlocked(version=2.1.330,reason=asks nothing)',
  ])
})

test('unverified approvals make a connected tool a warning', () => {
  const state = vendorState({
    ...base,
    connected: true,
    approvalsUnverified: true,
    status: status(),
  })
  assert.equal(state.tone, 'warning')
})

test('a program that must be installed again is an error', () => {
  const incomplete = vendorState({
    ...base,
    status: status({
      state: 'needs_reinstall',
      reason: 'incomplete',
      installedVersion: null,
    }),
  })
  assert.equal(incomplete.tone, 'error')
  assert.equal(
    lineText(incomplete, render),
    'settings.cliTools.state.needsReinstallIncomplete',
  )
  const platform = vendorState({
    ...base,
    status: status({
      state: 'needs_reinstall',
      reason: 'platform',
      installedVersion: null,
    }),
  })
  assert.equal(
    lineText(platform, render),
    'settings.cliTools.state.needsReinstallPlatform',
  )
})

test('an unsupported platform or a missing tested version is an error', () => {
  for (const state of ['unsupported', 'no_tested_version'] as const) {
    const result = vendorState({
      ...base,
      status: status({ state, installedVersion: null }),
    })
    assert.equal(result.tone, 'error', state)
  }
})

test('without a status the row says it is unavailable, unless a connection is stored', () => {
  assert.equal(line({ ...base }), 'settings.cliTools.statusUnavailable')
  assert.equal(vendorState({ ...base }).tone, 'neutral')
  const connected = vendorState({ ...base, connected: true })
  assert.equal(
    lineText(connected, render),
    'settings.cliTools.statusUnavailable · settings.cliDelegate.connected',
  )
  assert.equal(connected.tone, 'ready')
})

test('an endpoint shows its address and its models; no models is a warning', () => {
  const ready = endpointState({
    baseUrl: 'http://gpu:11434/v1',
    modelCount: 14,
  })
  assert.equal(
    lineText(ready, render),
    'http://gpu:11434/v1 · settings.modelServers.models#14',
  )
  assert.equal(ready.tone, 'ready')
  const empty = endpointState({ baseUrl: null, modelCount: 0 })
  assert.equal(lineText(empty, render), 'settings.modelServers.models#0')
  assert.equal(empty.tone, 'warning')
})

test('the list is the listed vendors in catalog order, the endpoints by name, then the local models', () => {
  const entries = providerListEntries({
    vendors: ['claude', 'codex', 'abacusai'],
    vendorListed: (vendor) => vendor !== 'codex',
    endpoints: [
      { id: 'b', name: 'School server' },
      { id: 'a', name: 'GPU machine' },
    ],
    accounts: [],
  })
  assert.deepEqual(
    entries.map((entry) => `${entry.kind}:${entry.key}`),
    [
      'vendor:claude',
      'vendor:abacusai',
      'endpoint:a',
      'endpoint:b',
      'local:local',
    ],
  )
})

test('with no vendor listed (a phone) the list has endpoints and the local models only', () => {
  const entries = providerListEntries({
    vendors: ['claude', 'codex', 'abacusai'],
    vendorListed: () => false,
    endpoints: [],
    accounts: [],
  })
  assert.deepEqual(
    entries.map((entry) => entry.kind),
    ['local'],
  )
})

test('every account has its own row, oldest first, in place of the vendor row (spec 128)', () => {
  const entries = providerListEntries({
    vendors: ['claude', 'codex'],
    vendorListed: () => true,
    endpoints: [],
    accounts: [
      { id: 'c2', vendor: 'claude', createdAt: 20 },
      { id: 'c1', vendor: 'claude', createdAt: 10 },
    ],
  })
  assert.deepEqual(
    entries.map((entry) => `${entry.kind}:${entry.key}`),
    ['account:c1', 'account:c2', 'vendor:codex', 'local:local'],
  )
})

test('a provider that is switched off says so first and keeps the rest of its line', () => {
  const on = {
    ...base,
    status: status({ state: 'update_available' }),
    connected: true,
  }
  const off = vendorState({ ...on, enabled: false })
  assert.equal(off.tone, 'off')
  assert.equal(off.updateMark, false, 'no update is offered while it is off')
  assert.deepEqual(
    off.lead.slice(1).map(render),
    vendorState(on).lead.map(render),
    'the version and sign-in stay in the line',
  )
  assert.equal(render(off.lead[0]!), 'settings.providers.state.off')
  assert.equal(vendorState({ ...on, enabled: true }).tone, vendorState(on).tone)

  const endpoint = endpointState({
    baseUrl: 'http://localhost:1234',
    modelCount: 3,
    enabled: false,
  })
  assert.equal(endpoint.tone, 'off')
  assert.equal(render(endpoint.lead[0]!), 'settings.providers.state.off')
})

test('a device that cannot run delegates offers no vendor, also with synced accounts', () => {
  const entries = [
    { kind: 'account', key: 'a1', vendor: 'claude' },
    { kind: 'account', key: 'a2', vendor: 'claude' },
    { kind: 'vendor', key: 'codex' },
    { kind: 'local', key: 'local' },
  ]
  assert.deepEqual(addableVendors(entries, false), ['claude', 'codex'])
  assert.deepEqual(addableVendors(entries, true), [])
})

test('an account is named by its id, and an unknown id has no name', () => {
  rememberAccountNames([{ id: 'a1', name: 'Claude work' }])
  assert.equal(accountName('a1'), 'Claude work')
  assert.equal(accountName('a2'), undefined)
  assert.equal(accountName(undefined), undefined)
  rememberAccountNames([])
  assert.equal(accountName('a1'), undefined, 'a removed account is forgotten')
})

test('the report of a sign-in ends only the sign-in it belongs to', () => {
  const success = { status: 'success', providerId: 'a1' }
  const error = { status: 'error', providerId: 'a1' }
  assert.deepEqual(signInEnd(success, 'a1', []), { kind: 'ended' })
  assert.deepEqual(signInEnd(error, 'a1', []), { kind: 'ended' })
  assert.equal(signInEnd(success, 'a2', []), null, 'another account')
  assert.equal(signInEnd(error, undefined, []), null, 'not the new one')
  assert.deepEqual(signInEnd(success, undefined, []), {
    kind: 'added',
    id: 'a1',
  })
  assert.equal(signInEnd(success, undefined, ['a1']), null, 'a late report')
  assert.deepEqual(signInEnd({ status: 'error' }, undefined, []), {
    kind: 'ended',
  })
  assert.equal(signInEnd({ status: 'awaiting_code' }, undefined, []), null)
})
