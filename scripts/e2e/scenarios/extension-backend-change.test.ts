import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap, type FlowInstance } from '../lib/flows.ts'
import type { Page } from '../lib/page.ts'
import {
  openSettings,
  runAction,
  settingsTabs,
  wmSnapshot,
} from '../lib/settings.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  type BridgeAnswer,
  type InstalledExtension,
} from '../lib/extensions.ts'

// Spec 110, T057 part 2 (quickstart §4b, research R16): disabling or removing an extension while
// one of its backend calls runs asks what to do with the call. "Wait" lets the call finish and
// changes the extension after it; "end now" ends the call with `cancelled` and changes at once;
// "cancel" changes nothing and the call goes on. Updating asks the same way (the marketplace
// scene drives an update; it is not repeated here).

type Instance = Page & FlowInstance

/** The wall clock of one backend call (`RunBounds::DEFAULT.wall_clock`, research R5). */
const WALL_CLOCK_MS = 10_000

interface Listed {
  id: string
  state: string
  enabled: boolean
}

async function listed(page: Instance, extension: InstalledExtension) {
  return unwrap<Listed[]>(
    'extension_list',
    await page.invoke('extension_list'),
  ).find((e) => e.id === extension.id)
}

async function focusWindowOf(page: Instance, appId: string) {
  const snapshot = await wmSnapshot(page)
  const window = snapshot.windows.find((w) =>
    w.tabs.some((t) => t.appId === appId),
  )
  assert.ok(window, `a window shows ${appId}`)
  const focused = await runAction(page, 'wm.window.focus', {
    windowId: window.id,
  })
  assert.ok(focused.ok, JSON.stringify(focused))
}

/** Brings the extension's settings page to the front, opening the settings the first time. */
async function openDetail(page: Instance, extension: InstalledExtension) {
  const [settings] = settingsTabs(await wmSnapshot(page))
  if (settings) {
    const focused = await runAction(page, 'wm.window.focus', {
      windowId: settings.windowId,
    })
    assert.ok(focused.ok, JSON.stringify(focused))
  } else {
    await openSettings(page)
  }
  const onDetail = await page.exec<boolean>(
    `return !!document.querySelector('[data-testid="extension-enabled"]')`,
  )
  if (onDetail) return
  await page.click('settings-category-extensions')
  await page.click(
    `[data-testid="extension-row"][data-extension-id="${extension.id}"]`,
  )
}

async function ready(page: Instance, extension: InstalledExtension) {
  await page.waitForDisplayed(
    `[data-testid="extension-frame"][data-extension-id="${extension.id}"]`,
    20_000,
  )
  const until = Date.now() + 20_000
  while (Date.now() < until) {
    const done = await inFrame<boolean>(
      page,
      extension,
      `return document.documentElement.dataset.probeReady === '1'`,
    ).catch(() => false)
    if (done) return
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
  throw new Error(`${extension.title} was not ready`)
}

/**
 * Starts the call that waits on the host until the wall clock ends it, without waiting for it.
 * Answers when the frame sent it, the start of the host's wall clock.
 */
async function startCall(page: Instance, extension: InstalledExtension) {
  return inFrame<number>(
    page,
    extension,
    `window.callEnded = 0
     window.callStarted = Date.now()
     window.probe
       .request('extension_backend_call', { operation: 'wait', payload: null })
       .then((a) => { window.callAnswer = JSON.parse(JSON.stringify(a)); window.callEnded = Date.now() })
     return window.callStarted`,
  )
}

/**
 * How many calls of `extension` ended in each class, from its log. The frame that asked is gone
 * once the extension is disabled, so its answer cannot be read there.
 */
async function endedCalls(page: Instance, extension: InstalledExtension) {
  const entries = unwrap<{ metadata?: string }[]>(
    'extension_logs_read',
    await page.invoke('extension_logs_read', {
      extensionId: extension.id,
      level: null,
      limit: 100,
      before: null,
    }),
  )
  const classes = entries.map(
    (entry) => (JSON.parse(entry.metadata ?? '{}') as { class?: string }).class,
  )
  return {
    cancelled: classes.filter((c) => c === 'cancelled').length,
    timeout: classes.filter((c) => c === 'timeout').length,
  }
}

async function callOutcome(page: Instance, extension: InstalledExtension) {
  await focusWindowOf(page, `extension.${extension.id}`)
  return inFrame<BridgeAnswer | null>(
    page,
    extension,
    `return window.callEnded ? window.callAnswer : null`,
  )
}

const classOf = (answer: BridgeAnswer): unknown =>
  (answer.error?.details as { class?: string } | undefined)?.class

scenario('extension-backend-change', { timeoutMs: 420_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const backend = await install(page, fixture('e2e', 'backend-test'))

  const callsToEnd = async (expected: { cancelled: number; timeout: number }) =>
    ctx.waitFor(
      `the log to show ${JSON.stringify(expected)}`,
      async () => {
        const ended = await endedCalls(page, backend)
        return (
          ended.cancelled === expected.cancelled &&
          ended.timeout === expected.timeout
        )
      },
      { timeoutMs: 5_000 },
    )
  /** The extension open with a call running, and its settings page in front. */
  const running = async () => {
    await openFromLauncher(page, backend)
    await ready(page, backend)
    const dispatched = await startCall(page, backend)
    await openDetail(page, backend)
    return dispatched
  }
  const asked = async () => {
    await page.waitForDisplayed('extension-running-change', 10_000)
  }
  const isEnabled = async () => (await listed(page, backend))?.enabled === true
  const enable = async () => {
    await openDetail(page, backend)
    await page.click('extension-enabled')
    await ctx.waitFor('the extension to be enabled', isEnabled, {
      timeoutMs: 10_000,
    })
  }

  // "Cancel": nothing changes and the call goes on to its own end.
  await running()
  await page.click('extension-enabled')
  await asked()
  await page.click('extension-running-cancel')
  await ctx.waitFor(
    'the question to go',
    async () =>
      !(await page.exec<boolean>(
        `return !!document.querySelector('[data-testid="extension-running-change"]')`,
      )),
    { timeoutMs: 5_000 },
  )
  assert.equal(await isEnabled(), true, 'cancel changes nothing')
  const afterCancel = await ctx.waitFor(
    'the call to end by its wall clock',
    () => callOutcome(page, backend),
    { timeoutMs: WALL_CLOCK_MS + 5_000 },
  )
  assert.ok(afterCancel)
  assert.equal(classOf(afterCancel), 'timeout', JSON.stringify(afterCancel))
  ctx.step('"cancel": still enabled, the call ran to its own timeout')

  // "End now": the call ends with `cancelled` and the extension is disabled at once.
  await openDetail(page, backend)
  const before = await running()
  await page.click('extension-enabled')
  await asked()
  await page.click('extension-running-end')
  await ctx.waitFor(
    'the extension to be disabled',
    async () => !(await isEnabled()),
    { timeoutMs: 8_000 },
  )
  assert.ok(
    Date.now() - before < WALL_CLOCK_MS,
    'ending now does not wait for the call',
  )
  await callsToEnd({ cancelled: 1, timeout: 1 })
  ctx.step('"end now": the call is cancelled, disabled before its own end')

  // "Wait": the call runs to its end, the extension is disabled after it.
  await enable()
  const started = await running()
  await page.click('extension-enabled')
  await asked()
  await page.click('extension-running-wait')
  await page.waitForDisplayed('extension-running-end-now', 5_000)
  assert.equal(await isEnabled(), true, 'still enabled while it waits')
  await ctx.waitFor(
    'the extension to be disabled after the call',
    async () => !(await isEnabled()),
    { timeoutMs: WALL_CLOCK_MS + 8_000 },
  )
  assert.ok(
    Date.now() - started >= WALL_CLOCK_MS - 2_000,
    `disabled only after the call ended, took ${Date.now() - started} ms`,
  )
  await callsToEnd({ cancelled: 1, timeout: 2 })
  ctx.step('"wait": disabled only after the call ran to its own end')

  // A removal while a call runs asks the same way.
  await enable()
  await running()
  await page.click('extension-remove')
  await page.click('extension-remove-keep')
  await asked()
  await page.click('extension-running-end')
  await ctx.waitFor(
    'the extension to be removed',
    async () => (await listed(page, backend))?.state === 'removed',
    { timeoutMs: 8_000 },
  )
  // A removal deletes the extension's log, so how this call ended cannot be read here.
  ctx.step('removal with a running call: "end now" removes it at once')
})
