import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import {
  fixture,
  install,
  openFromLauncher,
  probeRequest,
  type BridgeAnswer,
} from '../lib/extensions.ts'

// An address nothing has to listen on: the question comes before any connection.
const LOOPBACK_URL = 'http://127.0.0.1:38491/'

// Spec 123, US2 (T046, quickstart M2): an extension that asks for an address on this computer gets
// a question that names the class, warns, and says the answer holds on this device only;
// "Verweigern" answers 1002 and the answer is remembered. Not a gate (e2e runs on `main`), so it
// names what it saw: the answer, the dialog's text and the warning's variant.
scenario('extension-loopback-question', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const probe = await install(page, fixture('e2e', 'probe'))
  await openFromLauncher(page, probe)

  const fetchAsync = () =>
    probeRequest(page, probe, 'extension_web_fetch', { url: LOOPBACK_URL })
  const described = (answer: BridgeAnswer) => JSON.stringify(answer)

  const asked = await fetchAsync()
  assert.equal(asked.error?.code, 1004, described(asked))
  assert.deepEqual(
    asked.error?.details,
    {
      resourceType: 'web',
      action: 'GET',
      target: 'loopback+http://127.0.0.1:38491/*',
      addressClass: 'loopback',
    },
    described(asked),
  )
  ctx.step('the call is answered 1004 and names the class')

  await page.waitForDisplayed('extension-permission-request', 10_000)
  await page.waitForDisplayed('extension-permission-class-warning', 10_000)
  const seen = await page.exec<{
    warning: string | null
    variant: string | null
    role: string | null
    summary: string | null
    dialog: string | null
  }>(
    `const warning = document.querySelector('[data-testid="extension-permission-class-warning"]')
     const klass = document.querySelector('[data-testid="extension-permission-class"]')
     const dialog = document.querySelector('[data-testid="extension-permission-request"]')
     return {
       warning: warning?.textContent?.trim() ?? null,
       variant: warning?.getAttribute('data-variant') ?? null,
       role: warning?.getAttribute('role') ?? null,
       summary: klass?.textContent?.trim() ?? null,
       dialog: dialog?.textContent?.replace(/\\s+/g, ' ').trim() ?? null,
     }`,
  )
  const diagnostics = JSON.stringify(seen)
  assert.equal(seen.role, 'alert', diagnostics)
  assert.equal(
    seen.variant,
    'caution',
    `one port is the narrow variant: ${diagnostics}`,
  )
  assert.match(
    seen.warning ?? '',
    /Programm auf diesem Computer|program on this computer/i,
    diagnostics,
  )
  assert.match(
    seen.summary ?? '',
    /Programm auf diesem Computer|program on this computer/i,
    diagnostics,
  )
  assert.match(
    seen.dialog ?? '',
    /nur auf diesem Gerät|this device only/i,
    `the per-device note: ${diagnostics}`,
  )
  ctx.step('the question warns and says it holds on this device only')

  await page.click('extension-permission-deny')
  // The dialog does not wait for the host to store the denial: a fetch inside that window still
  // joins the open question or opens a new one and gets 1004. Ask again until it is settled.
  let denied = await fetchAsync()
  for (
    let attempt = 0;
    denied.error?.code === 1004 && attempt < 20;
    attempt++
  ) {
    await new Promise((resolve) => setTimeout(resolve, 250))
    denied = await fetchAsync()
  }
  assert.equal(denied.error?.code, 1002, described(denied))
  ctx.step('denied, and the denial is remembered')
})
