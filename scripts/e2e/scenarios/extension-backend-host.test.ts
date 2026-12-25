import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { scenario } from '../lib/scenario.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
  reachableFromDevice,
  type BridgeAnswer,
} from '../lib/extensions.ts'
import { WALL_CLOCK_MS, classOf, ready } from '../lib/extension-backend.ts'

// Spec 110, T057 part 3 (quickstart §4 steps 7 and 8): a backend fetches from the web with the
// permission question a frame would get, and a question to the user answered after the wall clock
// still reaches the call, because the clock stands still while the user is asked (FR-028). The
// step names a file picker; that one is a system dialog the rig cannot drive, so the scene uses
// haex-vault's own confirmation, which waits the same way (`user_wait_tests.rs` has the picker).

const WEB_FETCH = 'extension_web_fetch'

async function serve(ctx: { onTeardown(end: () => void): void }, text: string) {
  const server = createServer((_req, res) => {
    res.writeHead(200, { 'content-type': 'text/plain' })
    res.end(text)
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  ctx.onTeardown(() => void server.close())
  const { port } = server.address() as AddressInfo
  reachableFromDevice(port)
  return `http://127.0.0.1:${port}`
}

scenario('extension-backend-host', { timeoutMs: 240_000 }, async (ctx) => {
  const allowed = await serve(ctx, 'hello backend')
  const refused = await serve(ctx, 'never read')
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const backend = await install(page, fixture('e2e', 'backend-test'))
  await openFromLauncher(page, backend)
  await ready(page, backend)

  // Step 7: the question of a frame's own request, in the extension's name; then it runs.
  const fetch = (url: string) =>
    probeRequest(page, backend, 'extension_backend_call', {
      operation: 'host',
      payload: { method: WEB_FETCH, params: { url, method: 'GET' } },
    })
  const asked = await fetch(`${allowed}/hello`)
  assert.equal(asked.error?.code, 1004, JSON.stringify(asked))
  assert.equal(
    (asked.error?.details as { target?: string } | undefined)?.target,
    `loopback+${allowed}/*`,
    JSON.stringify(asked),
  )
  await page.waitForDisplayed('extension-permission-request', 10_000)
  const question = await page.exec<string>(
    `return document.querySelector('[data-testid="extension-permission-request"]')?.closest('[role="dialog"]')?.textContent ?? ''`,
  )
  assert.ok(
    question.includes(backend.title),
    `the question names the extension: ${question}`,
  )
  await page.click('extension-permission-allow')
  const answer = await fetch(`${allowed}/hello`)
  assert.equal(answer.error, undefined, JSON.stringify(answer))
  const { status, body } = answer.result as { status: number; body: string }
  assert.equal(status, 200)
  assert.equal(Buffer.from(body, 'base64').toString(), 'hello backend')
  ctx.step('a web fetch of the backend asks once and then runs')

  const other = await fetch(`${refused}/`)
  assert.equal(other.error?.code, 1004, JSON.stringify(other))
  await page.waitForDisplayed('extension-permission-request', 10_000)
  await page.click('extension-permission-deny')
  const denied = await fetch(`${refused}/`)
  assert.equal(denied.error?.code, 1002, JSON.stringify(denied))
  assert.equal(classOf(denied), 'permission_denied', JSON.stringify(denied))
  ctx.step('another address asks again; denied, the call ends with the denial')

  // Step 8: the user answers after the wall clock is long over, and the call returns the answer.
  await inFrame(
    page,
    backend,
    `window.confirmed = null
     window.probe
       .request('extension_backend_call', {
         operation: 'host',
         payload: { method: 'extension_dialog_confirm', params: { message: 'Weiter?' } },
       })
       .then((a) => { window.confirmed = JSON.parse(JSON.stringify(a)) })`,
  )
  await page.waitForDisplayed('extension-dialog', 10_000)
  const shownAt = Date.now()
  await ctx.waitFor(
    'the wall clock to be over',
    () => Date.now() - shownAt > WALL_CLOCK_MS + 2_000,
    { fixed: true, timeoutMs: WALL_CLOCK_MS + 5_000 },
  )
  const confirmed = () =>
    inFrame<BridgeAnswer | null>(page, backend, 'return window.confirmed')
  assert.equal(await confirmed(), null, 'the call still waits for the user')
  await page.click('extension-dialog-confirm')
  const late = await ctx.waitFor('the call to return', confirmed, {
    timeoutMs: 5_000,
  })
  assert.equal(late?.error, undefined, JSON.stringify(late))
  assert.equal(late?.result, true)
  ctx.step('a question answered after the wall clock still returns its answer')
})
