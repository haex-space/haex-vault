import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { openSettings, waitForLocation } from '../lib/settings.ts'
import { vaultFiles } from '../lib/vault-files.ts'

const VAULT = 'e2e-selftest'
const RUN_TIMEOUT_MS = 180_000

type Report = {
  results: Array<{ suite: string; checkId: string; outcome: string }>
}

// Spec 111, T040 (US1, US6): a person declares a vault a test vault, runs the platform suite from the
// developer page, every check ends in an outcome, the saved report holds what the page showed, and
// deleting the run removes it from the page.
scenario('selftest-run', {}, async (ctx) => {
  const { passphrase } = ctx.credentials()
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: VAULT, passphrase })

  // Developer mode first (the page and the gate need it), then the declaration the page's button makes.
  unwrap(
    'extension_dev_mode_set',
    await instance.invoke('extension_dev_mode_set', { enabled: true }),
  )
  ctx.step('developer mode is on')

  await openSettings(instance)
  await instance.click('settings-category-developer')
  await instance.click('settings-row-developer.selfTest')
  await waitForLocation(instance, 'developer.selfTest')
  await instance.waitForDisplayed('selftest-view')
  await instance.waitForDisplayed('selftest-blocked')
  assert.equal(
    await instance.exec<string | null>(
      `return document.querySelector('[data-testid="selftest-blocked"]')?.dataset.reason ?? null`,
    ),
    'notATestVault',
    'a vault nobody declared is refused with its reason',
  )
  ctx.step('an undeclared vault says why the run cannot start')

  await instance.click('selftest-declare')
  await instance.waitForDisplayed('selftest-confirm-dialog')
  await instance.click('selftest-confirm')
  await instance.waitForDisplayed('selftest-undeclare')
  ctx.step('declared after the confirmation')

  // Only the platform suite: the others need the window, files and media the runner may not have.
  const suites = unwrap<Array<{ id: string }>>(
    'selftest_suites',
    await instance.invoke('selftest_suites'),
  )
  assert.ok(
    suites.some((suite) => suite.id === 'platform'),
    'the platform suite is listed',
  )
  for (const suite of suites.filter((entry) => entry.id !== 'platform')) {
    await instance.click(`selftest-suite-${suite.id}`)
  }
  await instance.click('selftest-start')
  await instance.waitForDisplayed('selftest-verdict', RUN_TIMEOUT_MS)
  ctx.step('the run ended')

  const shown = await instance.exec<Record<string, string>>(
    `const rows = [...document.querySelectorAll('[data-testid^="selftest-result-platform-"]')]
     return Object.fromEntries(rows.map((row) => [row.dataset.testid.slice('selftest-result-platform-'.length), row.dataset.outcome]))`,
  )
  assert.ok(Object.keys(shown).length > 0, 'the page shows results')
  for (const [check, outcome] of Object.entries(shown)) {
    assert.notEqual(outcome, 'pending', `${check} ended in an outcome`)
  }
  assert.deepEqual(
    await instance.exec<string[]>(
      `return [...document.querySelectorAll('[data-testid^="selftest-suite-title-"]')]
        .map((row) => row.dataset.testid.slice('selftest-suite-title-'.length))`,
    ),
    ['platform'],
    'the page shows only the selected suite',
  )
  ctx.step('every check ends in an outcome')

  const runs = unwrap<Array<{ runId: string }>>(
    'selftest_runs',
    await instance.invoke('selftest_runs'),
  )
  assert.equal(runs.length, 1, 'one run is stored')
  const saved = unwrap<{ path: string }>(
    'selftest_report_save',
    await instance.invoke('selftest_report_save', { runId: runs[0]!.runId }),
  )
  assert.ok(
    saved.path.endsWith(`${runs[0]!.runId}.json`),
    'the command returns the saved report path',
  )
  const files = vaultFiles(instance.root)
  assert.ok(
    files.selfTestReportExists(VAULT, runs[0]!.runId),
    'the report file is written',
  )
  const report = JSON.parse(
    files.readSelfTestReport(VAULT, runs[0]!.runId),
  ) as Report
  assert.deepEqual(
    Object.fromEntries(
      report.results
        .filter((result) => result.suite === 'platform')
        .map((result) => [result.checkId, result.outcome]),
    ),
    shown,
    'the saved file holds the results of the page',
  )
  ctx.step('the saved file holds the page results')

  await instance.click('selftest-run-delete')
  await instance.waitForDisplayed('selftest-confirm-dialog')
  await instance.click('selftest-confirm')
  await instance.waitForDisplayed('selftest-reports-empty')
  assert.deepEqual(
    unwrap<unknown[]>('selftest_runs', await instance.invoke('selftest_runs')),
    [],
    'the run is gone',
  )
  ctx.step('the deleted run is gone')
})
