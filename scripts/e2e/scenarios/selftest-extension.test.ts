import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { enabled } from '../lib/marketplace-flows.ts'
import {
  openSettings,
  runAction,
  waitForLocation,
  wmSnapshot,
} from '../lib/settings.ts'
import { vaultFiles } from '../lib/vault-files.ts'

const VAULT = 'e2e-selftest-extension'
const RUN_TIMEOUT_MS = 180_000

type Result = {
  suite: string
  checkId: string
  outcome: string
  detail: string | null
  source: string
  sourceName: string | null
}
type Status = {
  testExtensions: Array<{
    id: string
    title: string
    suites: Array<{ id: string }>
  }>
}

// Spec 111, T052 (US3, SC-002): a person installs the test extension from the developer page through
// the normal install dialog and runs its suite; the report names the extension as the source of its
// checks. With its file access denied in the vault, the same suite gives a failed check with the
// reason. The run's files lie in the system's temporary folder, so that is what the permission names.
scenario('selftest-extension', {}, async (ctx) => {
  const { passphrase } = ctx.credentials()
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: VAULT, passphrase })
  unwrap(
    'extension_dev_mode_set',
    await instance.invoke('extension_dev_mode_set', { enabled: true }),
  )
  unwrap('selftest_declare', await instance.invoke('selftest_declare'))

  await openSettings(instance)
  await instance.click('settings-category-developer')
  await instance.click('settings-row-developer.selfTest')
  await waitForLocation(instance, 'developer.selfTest')
  await instance.waitForDisplayed('selftest-suite-platform')
  await instance.click('selftest-test-extension-install')
  await instance.waitForDisplayed('extensions-install-confirm')
  await instance.click('extensions-install-confirm')

  const status = async () =>
    unwrap<Status>('selftest_status', await instance.invoke('selftest_status'))
  await ctx.waitFor(
    'the test extension to be installed',
    async () => (await status()).testExtensions.length === 1,
  )
  const extension = (await status()).testExtensions[0]!
  const suite = extension.suites[0]!.id
  await instance.waitForDisplayed(`selftest-suite-${suite}`)
  ctx.step('installed from the page, its suite is listed')

  const suites = unwrap<Array<{ id: string }>>(
    'selftest_suites',
    await instance.invoke('selftest_suites'),
  )
  for (const { id } of suites.filter((entry) => entry.id !== suite)) {
    await instance.click(`selftest-suite-${id}`)
  }

  // `BaseDirectory.Temp` of the app, below which it writes the files the suite streams.
  const temp = unwrap<string>(
    'plugin:path|resolve_directory',
    await instance.invoke('plugin:path|resolve_directory', { directory: 12 }),
  )
  const allowFiles = async (answer: 'granted' | 'denied') =>
    unwrap(
      'extension_permission_set',
      await instance.invoke('extension_permission_set', {
        args: {
          extensionId: extension.id,
          kind: 'filesystem',
          action: 'read',
          target: temp,
          status: answer,
        },
      }),
    )
  const ended = new Set<string>()
  /** Runs the chosen suite from the page and returns the results of its report. */
  async function run(): Promise<Result[]> {
    await instance.click('selftest-start')
    let runId: string | undefined
    await ctx.waitFor(
      'the run to end',
      async () => {
        const runs = unwrap<Array<{ runId: string; state: string }>>(
          'selftest_runs',
          await instance.invoke('selftest_runs'),
        )
        runId = runs.find(
          (entry) => entry.state !== 'running' && !ended.has(entry.runId),
        )?.runId
        return runId !== undefined
      },
      { timeoutMs: RUN_TIMEOUT_MS },
    )
    ended.add(runId!)
    await ctx.waitFor('the page to offer the next run', () =>
      enabled(instance, 'selftest-start'),
    )
    unwrap(
      'selftest_report_save',
      await instance.invoke('selftest_report_save', { runId }),
    )
    const report = vaultFiles(instance.root).readSelfTestReport(VAULT, runId!)
    return (JSON.parse(report) as { results: Result[] }).results
  }

  // The extension as a hidden tab of the window that shows this page: the run draws it in a window of
  // its own, and the page stays in front.
  const [shared] = (await wmSnapshot(instance)).windows
  assert.ok(shared, 'no window shows the page')
  const pageTab = shared.activeTabId
  for (const [action, input] of [
    ['wm.tab.new', { windowId: shared.id, appId: `extension.${extension.id}` }],
    ['wm.tab.activate', { tabId: pageTab }],
  ] as const) {
    const done = await runAction(instance, action, input)
    assert.ok(done.ok, `${action} failed: ${JSON.stringify(done)}`)
  }

  await allowFiles('granted')
  const passed = await run()
  const windows = (await wmSnapshot(instance)).windows
  assert.equal(windows.length, 2, 'the extension got no window of its own')
  assert.equal(
    windows.find((window) => window.id === shared.id)?.activeTabId,
    pageTab,
    'the run hid the page',
  )
  assert.ok(passed.length > 0, 'the extension delivered results')
  for (const result of passed) {
    const what = `${result.checkId}: ${result.detail}`
    assert.equal(result.outcome, 'passed', what)
    assert.equal(result.source, extension.id, what)
    assert.equal(result.sourceName, extension.title, what)
  }
  await instance.waitForDisplayed(`selftest-suite-title-${suite}`)
  ctx.step('every check of the extension passed and names it as the source')

  // The frame's log grows with every run. It once pushed the video out of view, where WebKitGTK does
  // not play it, so the eleventh run of a session failed.
  for (let count = 2; count <= 11; count++) {
    const video = (await run()).find(({ checkId }) => checkId === 'files.video')
    assert.equal(video?.outcome, 'passed', `run ${count}: ${video?.detail}`)
  }
  ctx.step('the video still plays in the eleventh run of the session')

  await allowFiles('denied')
  const refused = await run()
  const open = refused.find((result) => result.checkId === 'files.open')
  assert.equal(open?.outcome, 'failed', JSON.stringify(refused))
  assert.match(open?.detail ?? '', /1002: permission denied/)
  assert.equal(open?.source, extension.id)
  assert.equal(
    refused.find((result) => result.checkId === 'files.range-first')?.detail,
    'files.open did not pass',
    'what needs the stream is skipped, not failed',
  )
  ctx.step('a denied permission is a failed check with the reason')
})
