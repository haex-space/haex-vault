import assert from 'node:assert/strict'
import { deviceFiles } from '../lib/extension-files.ts'
import { scenario } from '../lib/scenario.ts'
import { unwrap, type FlowInstance } from '../lib/flows.ts'
import type { Page } from '../lib/page.ts'
import { WM, wmSnapshot } from '../lib/settings.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
  type BridgeAnswer,
  type InstalledExtension,
} from '../lib/extensions.ts'

// Spec 110, T057 part 2 (quickstart §4a, research R15): closing the last tab of an extension with a
// backend and running background activity asks once what to do with it. "End" ends the shell and
// the folder watch, "keep" closes the tab and lists both under the extension's background
// activity (ending them from there works), "stay" leaves the tab and everything running. An
// extension without a backend that runs a shell closes without a question, as before.

type Instance = Page & FlowInstance

interface Item {
  extensionId: string
  kind: string
  id: string
}

/** What the extension runs without a frame looking, as the host lists it. */
async function running(page: Instance, extension: InstalledExtension) {
  const items = unwrap<Item[]>(
    'extension_background_activity_list',
    await page.invoke('extension_background_activity_list', {}),
  )
  return items.filter((item) => item.extensionId === extension.id)
}

/** Repeats `request` after every answer of the permission question, as the SDK's client does. */
async function untilAllowed(
  page: Instance,
  request: () => Promise<BridgeAnswer>,
): Promise<BridgeAnswer> {
  const seen: string[] = []
  for (let asked = 0; asked < 6; asked++) {
    const answer = await request()
    if (answer.error?.code !== 1004) return answer
    seen.push(JSON.stringify(answer.error?.details))
    await page.waitForDisplayed('extension-permission-request', 10_000)
    // One request may need two permissions (the folder, then the shell), asked one per repeat. An
    // answer for once is used up by the next repeat, which then asks again: remember it.
    await page.click(
      '[data-testid="extension-permission-request"] [role="checkbox"]',
    )
    await page.click('extension-permission-allow')
  }
  throw new Error(`the permission was asked for six times: ${seen.join(' | ')}`)
}

async function tabsOf(page: Instance, extension: InstalledExtension) {
  const snapshot = await wmSnapshot(page)
  return snapshot.windows.flatMap((w) =>
    w.tabs.filter((t) => t.appId === `extension.${extension.id}`),
  )
}

/** Asks to close the tab the way a click on its close button does, without waiting for the answer. */
async function startClose(page: Instance, tabId: string) {
  await page.exec(
    `${WM}.runAction('wm.tab.close', { tabId: arguments[0] }).then((o) => { window.closeOutcome = JSON.stringify(o) })`,
    [tabId],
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

scenario('extension-backend-close', { timeoutMs: 420_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const files = deviceFiles()

  const backend = await install(page, fixture('e2e', 'backend-test'))
  const plain = await install(page, fixture('e2e', 'probe'))

  /** Opens the backend extension and starts a shell and a folder watch through its backend. */
  const openAndStart = async () => {
    await openFromLauncher(page, backend)
    await ready(page, backend)
    const started = await untilAllowed(page, () =>
      probeRequest(page, backend, 'extension_backend_call', {
        operation: 'activity',
        payload: { folder: files.folder },
      }),
    )
    assert.equal(started.error, undefined, JSON.stringify(started))
    await ctx.waitFor(
      'the shell and the watch to be listed',
      async () => (await running(page, backend)).length === 2,
      { timeoutMs: 10_000 },
    )
    const [tab] = await tabsOf(page, backend)
    assert.ok(tab, 'the extension is open in a tab')
    return tab.id
  }
  const closeAsks = async (tabId: string) => {
    await startClose(page, tabId)
    await page.waitForDisplayed('wm-close-confirm', 10_000)
    return page.exec<string>(
      `return document.querySelector('[data-testid="wm-close-confirm"]').textContent`,
    )
  }
  const tabGone = (extension: InstalledExtension) =>
    ctx.waitFor(
      `the tab of ${extension.title} to close`,
      async () => (await tabsOf(page, extension)).length === 0,
      { timeoutMs: 10_000 },
    )

  // Step 1: "end" ends both, then the tab closes.
  let tabId = await openAndStart()
  const question = await closeAsks(tabId)
  assert.ok(
    question.includes(backend.title),
    `the question names the extension: ${question}`,
  )
  assert.ok(
    /1 Shell/.test(question) && /1 Ordnerüberwachung/.test(question),
    `the question names what runs: ${question}`,
  )
  await page.click('wm-close-choice-end')
  await tabGone(backend)
  await ctx.waitFor(
    'nothing of the extension to run',
    async () => (await running(page, backend)).length === 0,
    { timeoutMs: 10_000 },
  )
  ctx.step('"end": the question names the extension, both end, the tab closes')

  // Step 2: "keep" closes the tab, both run on and are listed; ending one from the list ends it.
  tabId = await openAndStart()
  await closeAsks(tabId)
  await page.click('wm-close-choice-keep')
  await tabGone(backend)
  const kept = await running(page, backend)
  assert.deepEqual(kept.map((item) => item.kind).sort(), ['fileWatch', 'shell'])
  const shell = kept.find((item) => item.kind === 'shell')
  assert.ok(shell)
  unwrap(
    'extension_background_activity_end',
    await page.invoke('extension_background_activity_end', {
      extensionId: backend.id,
      kind: 'shell',
      id: shell.id,
    }),
  )
  await ctx.waitFor(
    'the ended shell to leave the list',
    async () =>
      (await running(page, backend)).map((item) => item.kind).join() ===
      'fileWatch',
    { timeoutMs: 10_000 },
  )
  unwrap(
    'extension_background_activity_end',
    await page.invoke('extension_background_activity_end', {
      extensionId: backend.id,
    }),
  )
  ctx.step(
    '"keep": the tab closes, both are listed, ending from the list works',
  )

  // Step 3: "stay" leaves the tab and everything as it was.
  tabId = await openAndStart()
  await closeAsks(tabId)
  await page.click('wm-close-cancel')
  await ctx.waitFor(
    'the question to go',
    async () =>
      !(await page.exec<boolean>(
        `return !!document.querySelector('[data-testid="wm-close-confirm"]')`,
      )),
    { timeoutMs: 5_000 },
  )
  assert.equal((await tabsOf(page, backend)).length, 1, 'the tab stays')
  assert.equal((await running(page, backend)).length, 2, 'nothing ended')
  ctx.step('"stay": the tab and both activities remain')

  // Step 4: an extension without a backend that runs a shell closes without a question.
  await openFromLauncher(page, plain)
  await ready(page, plain)
  const shellOfPlain = await untilAllowed(page, () =>
    probeRequest(page, plain, 'extension_shell_create', {
      options: { shell: '/bin/sh', cols: 80, rows: 24 },
    }),
  )
  assert.equal(shellOfPlain.error, undefined, JSON.stringify(shellOfPlain))
  const [plainTab] = await tabsOf(page, plain)
  assert.ok(plainTab)
  await startClose(page, plainTab.id)
  await tabGone(plain)
  assert.equal(
    await page.exec<boolean>(
      `return !!document.querySelector('[data-testid="wm-close-confirm"]')`,
    ),
    false,
    'no question for an extension without a backend',
  )
  await ctx.waitFor(
    'the shell of the plain extension to end with its frame',
    async () => (await running(page, plain)).length === 0,
    { timeoutMs: 10_000 },
  )
  ctx.step('without a backend: no question, the shell ends with the tab')
})
