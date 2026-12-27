// `pnpm check:selftest` (spec 111): what the developer page does with the answers of the backend:
// the rows of a run, the counts, what the gate blocks, what the page offers, the confirmations and the
// events of a run. Pure modules, loaded with Node type-stripping.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  FIRST_RUN_STEPS,
  applyProgress,
  applyState,
  confirmationOf,
  countsOf,
  isRunning,
  offersOf,
  rowsOf,
  startBlockOf,
  verdictOf,
} from '../src/lib/selftest.ts'
import {
  SETTINGS_CATEGORIES,
  SETTINGS_LOCATIONS,
  categoriesFor,
  locationFor,
} from '../src/lib/settings/registry.ts'
import type { ReportResult } from '../src/types/bindings/ReportResult.ts'
import type { SelfTestStatus } from '../src/types/bindings/SelfTestStatus.ts'
import type { SuiteInfo } from '../src/types/bindings/SuiteInfo.ts'

function result(
  suite: string,
  checkId: string,
  outcome: string,
  overrides: Partial<ReportResult> = {},
): ReportResult {
  return {
    suite,
    checkId,
    name: `${suite}.${checkId}`,
    outcome,
    durationMs: 1,
    detail: null,
    tried: null,
    value: null,
    unit: null,
    target: null,
    judged: null,
    source: 'app',
    sourceName: null,
    ...overrides,
  }
}

function status(overrides: Partial<SelfTestStatus> = {}): SelfTestStatus {
  return {
    developerMode: true,
    eligibility: { kind: 'declared' },
    declaredAtMs: 1,
    referenceDevice: false,
    published: false,
    activeRun: null,
    testExtensions: [],
    ...overrides,
  }
}

const SUITES: SuiteInfo[] = [
  {
    id: 'platform',
    name: null,
    extension: null,
    checks: [
      { id: 'os', name: 'Operating system', dependsOn: [] },
      { id: 'webview', name: 'Web view', dependsOn: [] },
    ],
  },
  {
    id: 'files',
    name: null,
    extension: null,
    checks: [{ id: 'big', name: 'Big file', dependsOn: [] }],
  },
]

function localeTree(locale: 'de' | 'en'): unknown {
  const url = new URL(`../src/i18n/locales/${locale}.json`, import.meta.url)
  return JSON.parse(readFileSync(url, 'utf8'))
}

function textOf(locale: 'de' | 'en', key: string): unknown {
  let node: unknown = localeTree(locale)
  for (const part of key.split('.')) {
    if (typeof node !== 'object' || node === null) return undefined
    node = (node as Record<string, unknown>)[part]
  }
  return node
}

test('every check of a suite is a row, pending until its result arrives, in the order of the suites', () => {
  const rows = rowsOf(SUITES, [result('platform', 'webview', 'passed')])
  assert.deepEqual(
    rows.map((suite) => suite.id),
    ['platform', 'files'],
  )
  assert.deepEqual(
    rows[0]!.rows.map((row) => [row.checkId, row.status]),
    [
      ['os', 'pending'],
      ['webview', 'passed'],
    ],
  )
  assert.equal(rows[0]!.rows[1]!.result?.outcome, 'passed')
  assert.equal(rows[1]!.rows[0]!.status, 'pending')
})

test('a result no suite listed gets a row under its own suite, after the known ones', () => {
  const rows = rowsOf(SUITES, [
    result('platform', 'extra', 'failed', { name: 'Extra' }),
    result('extension', 'tool', 'skipped'),
  ])
  assert.deepEqual(
    rows.map((suite) => suite.id),
    ['platform', 'files', 'extension'],
  )
  const platform = rows[0]!.rows
  assert.deepEqual(
    platform.map((row) => row.checkId),
    ['os', 'webview', 'extra'],
  )
  assert.equal(platform[2]!.name, 'Extra')
  assert.equal(platform[2]!.status, 'failed')
})

test('the counts follow the outcomes and a measurement is neither a pass nor a fail', () => {
  const counts = countsOf([
    result('a', '1', 'passed'),
    result('a', '2', 'passed'),
    result('a', '3', 'failed'),
    result('a', '4', 'skipped'),
    result('a', '5', 'notApplicable'),
    result('a', '6', 'measurement'),
  ])
  assert.deepEqual(counts, {
    passed: 2,
    failed: 1,
    skipped: 1,
    notApplicable: 1,
    measurements: 1,
  })
  assert.deepEqual(countsOf([]), {
    passed: 0,
    failed: 0,
    skipped: 0,
    notApplicable: 0,
    measurements: 0,
  })
})

test('the verdict: failed with one failure, stopped as it was ended, otherwise passed', () => {
  const ok = countsOf([result('a', '1', 'passed')])
  const bad = countsOf([result('a', '1', 'failed')])
  assert.equal(verdictOf(ok, 'done'), 'passed')
  assert.equal(verdictOf(bad, 'done'), 'failed')
  assert.equal(verdictOf(ok, 'stopped'), 'stopped')
  assert.equal(verdictOf(bad, 'interrupted'), 'interrupted')
})

test('a result of the shown run is added, a repeated check replaces its row, another run is ignored', () => {
  const first = applyProgress([], 'run-1', {
    runId: 'run-1',
    result: result('a', '1', 'failed'),
  })
  assert.equal(first.length, 1)
  const again = applyProgress(first, 'run-1', {
    runId: 'run-1',
    result: result('a', '1', 'passed'),
  })
  assert.deepEqual(
    again.map((row) => row.outcome),
    ['passed'],
  )
  const other = applyProgress(again, 'run-1', {
    runId: 'run-2',
    result: result('a', '2', 'passed'),
  })
  assert.equal(other, again)
  // Nothing is shown before a run started on this page.
  assert.equal(
    applyProgress([], null, {
      runId: 'run-1',
      result: result('a', '1', 'passed'),
    }).length,
    0,
  )
})

test('a state event of the shown run sets its state, one of another run does not', () => {
  assert.equal(
    applyState('running', 'run-1', { runId: 'run-1', state: 'done' }),
    'done',
  )
  assert.equal(
    applyState('running', 'run-1', { runId: 'run-2', state: 'done' }),
    'running',
  )
  assert.equal(isRunning('running'), true)
  assert.equal(isRunning('done'), false)
  assert.equal(isRunning(null), false)
})

test('the gate blocks the start with the reason, a run in progress blocks a second', () => {
  assert.equal(startBlockOf(status(), false), null)
  assert.equal(
    startBlockOf(
      status({
        developerMode: false,
        eligibility: { kind: 'refused', reason: 'developerModeOff' },
      }),
      false,
    ),
    'developerModeOff',
  )
  assert.equal(
    startBlockOf(
      status({ eligibility: { kind: 'refused', reason: 'notATestVault' } }),
      false,
    ),
    'notATestVault',
  )
  assert.equal(startBlockOf(status(), true), 'running')
  assert.equal(startBlockOf(status({ activeRun: 'run-9' }), false), 'running')
})

test('the page offers the declaration only in a vault of the own, the published vault offers none of the three', () => {
  assert.deepEqual(
    offersOf(
      status({
        eligibility: { kind: 'refused', reason: 'notATestVault' },
        declaredAtMs: null,
      }),
    ),
    { declare: true, undeclare: false, reference: false },
  )
  assert.deepEqual(offersOf(status()), {
    declare: false,
    undeclare: true,
    reference: true,
  })
  assert.deepEqual(offersOf(status({ published: true, declaredAtMs: null })), {
    declare: false,
    undeclare: false,
    reference: false,
  })
  assert.deepEqual(
    offersOf(
      status({
        developerMode: false,
        eligibility: { kind: 'refused', reason: 'developerModeOff' },
      }),
    ),
    { declare: false, undeclare: false, reference: false },
  )
})

test('every confirmation names what is lost or done, and only a deletion is destructive', () => {
  for (const action of [
    'declare',
    'undeclare',
    'referenceOn',
    'referenceOff',
    'deleteRun',
    'deleteAll',
  ] as const) {
    const confirmation = confirmationOf(action)
    for (const locale of ['de', 'en'] as const) {
      for (const key of [
        confirmation.titleKey,
        confirmation.bodyKey,
        confirmation.confirmKey,
      ]) {
        assert.equal(typeof textOf(locale, key), 'string', `${locale} ${key}`)
      }
    }
    assert.equal(
      confirmation.destructive,
      action === 'deleteRun' || action === 'deleteAll',
      action,
    )
  }
  const declare = String(textOf('en', confirmationOf('declare').bodyKey))
  assert.match(declare, /reads/i)
  assert.match(declare, /does not sync/i)
})

test('the first run is four steps in the order of the spec, each with a text in both languages', () => {
  assert.deepEqual(
    FIRST_RUN_STEPS.map((step) => step.id),
    ['openVault', 'developerMode', 'run', 'save'],
  )
  for (const step of FIRST_RUN_STEPS) {
    for (const locale of ['de', 'en'] as const) {
      assert.equal(
        typeof textOf(locale, step.key),
        'string',
        `${locale} ${step.key}`,
      )
    }
  }
})

test('the developer category is listed only while developer mode is on, with the self-test as its row', () => {
  const ids = (on: boolean) => categoriesFor(on).map((category) => category.id)
  assert.ok(!ids(false).includes('developer'))
  assert.ok(ids(true).includes('developer'))
  assert.deepEqual(
    ids(true).filter((id) => id !== 'developer'),
    ids(false),
  )
  assert.ok(SETTINGS_CATEGORIES.some((category) => category.id === 'developer'))
  const row = SETTINGS_LOCATIONS.find(
    (location) => location.id === 'developer.selfTest',
  )
  assert.ok(row)
  assert.equal(row.overviewRow, true)
  assert.equal(
    locationFor('/developer/self-test')?.location.id,
    'developer.selfTest',
  )
})

test('the page shows text only: no v-html, and every control carries a data-testid', () => {
  const folder = new URL(
    '../src/components/settings/developer/',
    import.meta.url,
  )
  for (const file of [
    'SelfTestView.vue',
    'RunView.vue',
    'ReportView.vue',
    'ConfirmDialog.vue',
    'DeclarationView.vue',
    'GuideView.vue',
    'TestExtensionView.vue',
  ]) {
    const source = readFileSync(new URL(file, folder), 'utf8')
    assert.ok(!source.includes('v-html'), file)
    for (const tag of source.match(
      /<(UiButton|ShadcnSwitch|ShadcnCheckbox)\b[^>]*>/g,
    ) ?? []) {
      assert.match(tag, /data-testid/, `${file}: ${tag}`)
    }
  }
})

test('declaring and ending a test vault refreshes every open banner', () => {
  const banner = readFileSync(
    new URL(
      '../src/components/settings/developer/TestVaultBanner.vue',
      import.meta.url,
    ),
    'utf8',
  )
  const commands = readFileSync(
    new URL('../src-tauri/src/selftest/commands.rs', import.meta.url),
    'utf8',
  )
  assert.match(
    banner,
    /listen<SelfTestStatus>\([\s\S]*?'selftest-status-changed'/,
  )
  assert.match(banner, /onUnmounted\(\(\) => unlisten\?\.\(\)\)/)
  for (const command of ['selftest_declare', 'selftest_undeclare']) {
    const body = commands.split(`pub async fn ${command}(`)[1]
    assert.ok(body, command)
    assert.match(body, /emit_status_changed\(&app, &status\)/, command)
  }
  assert.match(commands, /app\.emit\("selftest-status-changed", status\)/)
})

test('the published-vault refusal has a translation in both locales', () => {
  for (const locale of ['de', 'en'] as const) {
    assert.equal(typeof textOf(locale, 'errors.publishedTestVault'), 'string')
  }
})

test('a result of an extension with the ids of a check of the app does not take its row', () => {
  const app = result('platform', 'os', 'failed')
  const other = result('platform', 'os', 'passed', { source: 'ext-1' })
  const live = applyProgress([app], 'run-1', { runId: 'run-1', result: other })
  assert.deepEqual(live, [app, other])
  const rows = rowsOf(SUITES, live)
  assert.deepEqual(
    rows[0]!.rows.map((row) => [row.checkId, row.status]),
    [
      ['os', 'failed'],
      ['webview', 'pending'],
    ],
  )
  assert.deepEqual(
    rows.map((suite) => suite.id),
    ['platform', 'files', 'ext-1/platform'],
  )
})

test('the results of an extension go under its listed suite, not under the app suite of that name', () => {
  const listed: SuiteInfo[] = [
    ...SUITES,
    {
      id: 'ext-1/files',
      name: 'File streams',
      extension: 'Self-test',
      checks: [],
    },
  ]
  const rows = rowsOf(listed, [
    result('files', 'stream.open', 'passed', { source: 'ext-1' }),
    result('files', 'big', 'passed'),
  ])
  assert.deepEqual(
    rows.map((suite) => [suite.id, suite.rows.map((row) => row.checkId)]),
    [
      ['platform', ['os', 'webview']],
      ['files', ['big']],
      ['ext-1/files', ['stream.open']],
    ],
  )
})

test('without a test extension the page offers to install it through the normal install dialog', () => {
  const view = readFileSync(
    new URL(
      '../src/components/settings/developer/TestExtensionView.vue',
      import.meta.url,
    ),
    'utf8',
  )
  const page = readFileSync(
    new URL(
      '../src/components/settings/developer/SelfTestView.vue',
      import.meta.url,
    ),
    'utf8',
  )
  assert.match(view, /status\.testExtensions\?\.length === 0/)
  assert.match(
    view,
    /<ExtensionsInstallDialog[\s\S]*?:source="\{ kind: 'selfTest' \}"/,
  )
  assert.match(page, /<SettingsDeveloperTestExtensionView/)
  for (const locale of ['de', 'en'] as const) {
    for (const key of ['missing', 'install']) {
      assert.equal(
        typeof textOf(locale, `settings.selfTest.testExtension.${key}`),
        'string',
        `${locale}: ${key}`,
      )
    }
  }
})
