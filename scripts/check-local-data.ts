// `pnpm check:local-data` (spec 112): what the page of the device-local data does with the list the
// backend returns.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { ALL_ACTIONS } from '../src/lib/actions/catalog.ts'
import { listAgentActions } from '../src/lib/actions/agentTools.ts'
import {
  clearAllConfirmation,
  clearAllPlan,
  clearAllResultOf,
  confirmationOf,
  deletionFailureOf,
  deletionResultOf,
  formatKindSize,
  groupKinds,
  isExtensionKind,
  lossKey,
  offersDeletion,
  offersSharedSwitch,
  reasonKey,
  textKey,
  totalBytes,
} from '../src/lib/localData.ts'
import type { LocalDataKind } from '../src/types/bindings/LocalDataKind.ts'

function kind(
  id: string,
  overrides: Partial<LocalDataKind> = {},
): LocalDataKind {
  return {
    id,
    scope: 'vault',
    class: 'clearable',
    bytes: 0,
    canClear: false,
    busy: false,
    ...overrides,
  }
}

test('vault kinds come above shared kinds, clearable apart from protected', () => {
  const grouped = groupKinds([
    kind('models', { scope: 'shared' }),
    kind('device-keys', { class: 'protected' }),
    kind('agent-log'),
    kind('installation', { scope: 'shared', class: 'protected' }),
    kind('self-test'),
  ])
  assert.deepEqual(
    grouped.vault.clearable.map((k) => k.id),
    ['agent-log', 'self-test'],
  )
  assert.deepEqual(
    grouped.vault.protected.map((k) => k.id),
    ['device-keys'],
  )
  assert.deepEqual(
    grouped.shared.clearable.map((k) => k.id),
    ['models'],
  )
  assert.deepEqual(
    grouped.shared.protected.map((k) => k.id),
    ['installation'],
  )
  assert.deepEqual(Object.keys(grouped), ['vault', 'shared'])
})

test('sizes use the format of the rest of the app, and the total is their sum', () => {
  assert.equal(formatKindSize(0), '0 Bytes')
  assert.equal(formatKindSize(1536), '1.50 KiB')
  assert.equal(formatKindSize(3 * 1024 * 1024), '3.00 MiB')
  assert.equal(
    totalBytes([kind('a', { bytes: 10 }), kind('b', { bytes: 32 })]),
    42,
  )
  assert.equal(totalBytes([]), 0)
})

test('an empty kind offers no deletion, a protected kind never does', () => {
  assert.equal(offersDeletion(kind('a', { canClear: true })), true)
  assert.equal(
    offersDeletion(kind('a', { canClear: false, bytes: 4096 })),
    false,
  )
  assert.equal(
    offersDeletion(kind('b', { class: 'protected', canClear: true })),
    false,
  )
})

test('the texts of a kind are keyed by its id, an extension kind shares one set', () => {
  assert.equal(
    textKey(kind('agent-log'), 'name'),
    'settings.localData.kinds.agent-log.name',
  )
  assert.equal(lossKey(kind('cache')), 'settings.localData.kinds.cache.loss')
  assert.equal(
    reasonKey(kind('device-keys')),
    'settings.localData.kinds.device-keys.reason',
  )
  const extension = kind('extension-data:5b0f1c9e-0000-0000-0000-000000000001')
  assert.equal(isExtensionKind(extension), true)
  assert.equal(isExtensionKind(kind('agent-log')), false)
  assert.equal(textKey(extension, 'name'), 'settings.localData.extensionName')
  assert.equal(textKey(extension, 'loss'), 'settings.localData.extensionLoss')
  assert.equal(
    textKey(extension, 'reason'),
    'settings.localData.extensionReason',
  )
  assert.equal(
    textKey(extension, 'purpose'),
    'settings.localData.extensionPurpose',
  )
})

test('a shared kind adds the sentence that the other vaults lose it too', () => {
  assert.deepEqual(confirmationOf(kind('cache', { scope: 'shared' })), {
    lossKey: 'settings.localData.kinds.cache.loss',
    sharedWarningKey: 'settings.localData.sharedWarning',
  })
  assert.deepEqual(confirmationOf(kind('agent-log')), {
    lossKey: 'settings.localData.kinds.agent-log.loss',
    sharedWarningKey: null,
  })
})

test('a complete deletion reports the freed space and nothing else', () => {
  assert.deepEqual(
    deletionResultOf({
      freedBytes: 4096,
      compacted: true,
      left: [],
    }),
    {
      freedBytes: 4096,
      needsBytes: null,
      complete: true,
      left: [],
      measurementError: null,
    },
  )
})

test('a deletion that skipped the compaction is not complete and says how much room it needs', () => {
  const result = deletionResultOf({
    freedBytes: 0,
    compacted: false,
    needsBytes: 9000,
    left: [],
  })
  assert.equal(result.complete, false)
  assert.equal(result.needsBytes, 9000)
})

test('a deletion that left something is not complete and names it', () => {
  const left = [{ what: 'write-ahead log', why: 'old pages may remain' }]
  const result = deletionResultOf({
    freedBytes: 10,
    compacted: true,
    left,
  })
  assert.equal(result.complete, false)
  assert.deepEqual(result.left, left)
})

test('a size that could not be read is passed on, so the number is not shown as exact', () => {
  assert.equal(
    deletionResultOf({
      freedBytes: 5,
      compacted: true,
      left: [],
      measurementError: 'permission denied',
    }).measurementError,
    'permission denied',
  )
})

test('a kind in use gives its reason, a refused id and any other error are told apart', () => {
  assert.deepEqual(
    deletionFailureOf({
      kind: 'LocalDataBusy',
      kindId: 'models',
      reason: 'a download runs',
    }),
    { kind: 'busy', reason: 'a download runs' },
  )
  assert.deepEqual(
    deletionFailureOf({ kind: 'LocalDataProtected', kindId: 'device-keys' }),
    { kind: 'refused' },
  )
  assert.deepEqual(
    deletionFailureOf({ kind: 'LocalDataNotFound', kindId: 'nothing' }),
    { kind: 'refused' },
  )
  assert.deepEqual(deletionFailureOf(new Error('disk')), { kind: 'failed' })
  assert.deepEqual(deletionFailureOf(null), { kind: 'failed' })
})

test('deleting a kind is a guardrail: no agent is offered it (FR-009)', () => {
  const action = ALL_ACTIONS.find((a) => a.id === 'settings.localData.clear')
  assert.ok(action, 'the action is in the catalog')
  assert.equal(action.scope, 'guardrails')
  assert.equal(action.agentCallable, false)
  assert.equal(action.effect, 'destructive')
  const offered = listAgentActions(ALL_ACTIONS, (key) => key).map(
    (o) => o.actionId,
  )
  assert.ok(!offered.includes('settings.localData.clear'))
})

test('delete everything plans the clearable kinds with data and no shared kind without the switch', () => {
  const kinds = [
    kind('agent-log', { canClear: true }),
    kind('window-session'),
    kind('storage-tests', { class: 'protected', canClear: true }),
    kind('models', { scope: 'shared', canClear: true }),
  ]
  assert.deepEqual(
    clearAllPlan(kinds, false).map((k) => k.id),
    ['agent-log'],
  )
  assert.deepEqual(
    clearAllPlan(kinds, true).map((k) => k.id),
    ['agent-log', 'models'],
  )
})

test('the switch for shared kinds is offered only when a shared kind has data to delete', () => {
  assert.equal(
    offersSharedSwitch([kind('agent-log', { canClear: true })]),
    false,
  )
  assert.equal(
    offersSharedSwitch([kind('models', { scope: 'shared' })]),
    false,
    'a shared kind without data',
  )
  assert.equal(
    offersSharedSwitch([kind('models', { scope: 'shared', canClear: true })]),
    true,
  )
})

test('the combined confirmation lists every loss once and the shared sentence only with the switch', () => {
  const kinds = [
    kind('agent-log', { canClear: true }),
    kind('agent-log', { canClear: true }),
    kind('models', { scope: 'shared', canClear: true }),
  ]
  const without = clearAllConfirmation(kinds, false)
  assert.deepEqual(
    without.losses.map((l) => l.lossKey),
    ['settings.localData.kinds.agent-log.loss'],
    'one entry for a loss, however often it is planned',
  )
  assert.equal(without.sharedWarningKey, null)
  const withShared = clearAllConfirmation(kinds, true)
  assert.deepEqual(
    withShared.losses.map((l) => l.lossKey),
    [
      'settings.localData.kinds.agent-log.loss',
      'settings.localData.kinds.models.loss',
    ],
  )
  assert.equal(withShared.sharedWarningKey, 'settings.localData.sharedWarning')
  assert.equal(
    clearAllConfirmation([kind('agent-log', { canClear: true })], true)
      .sharedWarningKey,
    null,
    'no shared kind in the plan, no sentence about other vaults',
  )
})

test('the result of deleting everything keeps one entry per kind and adds up what was freed', () => {
  const result = clearAllResultOf([
    {
      kindId: 'agent-log',
      freedBytes: 100,
      compacted: true,
      left: [],
    },
    {
      kindId: 'window-session',
      freedBytes: 0,
      compacted: true,
      left: [{ what: 'window-session', why: 'it is being deleted' }],
    },
  ])
  assert.equal(result.freedBytes, 100)
  assert.deepEqual(
    result.kinds.map((k) => [k.kindId, k.complete]),
    [
      ['agent-log', true],
      ['window-session', false],
    ],
  )
  assert.equal(result.kinds[1]!.left[0]!.why, 'it is being deleted')
})

test('the clear-all result explains skipped compaction and incomplete measurement', () => {
  const view = readFileSync('src/components/settings/LocalDataView.vue', 'utf8')
  const start = view.indexOf('async function clearAllAsync()')
  const end = view.indexOf('async function clearAsync()', start)
  const handler = view.slice(start, end)
  assert.notEqual(start, -1)
  assert.notEqual(end, -1)
  assert.match(
    handler,
    /kindIds:\s*clearAllPlan\([\s\S]*?map\(\(kind\) => kind\.id\)/,
  )
  assert.match(
    handler,
    /outcome\.needsBytes === null[\s\S]*?resultNeedsRoom[\s\S]*?formatKindSize\(outcome\.needsBytes\)/,
  )
  assert.match(
    handler,
    /result\.kinds\.every\([\s\S]*?outcome\.complete && outcome\.measurementError === null[\s\S]*?\)/,
  )
  assert.match(
    handler,
    /outcome\.measurementError === null[\s\S]*?resultMeasurement/,
  )
})

test('the action that deletes everything is a guardrail no agent calls', () => {
  const action = ALL_ACTIONS.find(
    (candidate) => candidate.id === 'settings.localData.clearAll',
  )
  assert.ok(action, 'listed in the catalog')
  assert.equal(action.scope, 'guardrails')
  assert.equal(action.effect, 'destructive')
  assert.equal(action.agentCallable, false)
  assert.ok(action.input.properties)
  assert.deepEqual(action.input.properties.kindIds, {
    type: 'array',
    items: { type: 'string' },
    description:
      'The ids of the kinds listed in the confirmation as clearable.',
  })
  assert.deepEqual(action.input.required, ['kindIds'])
  assert.ok(
    !listAgentActions(ALL_ACTIONS, (key) => key).some(
      (candidate) => candidate.actionId === action.id,
    ),
    'not in the actions an agent may call',
  )
})
