import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { unwrap } from '../lib/flows.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
  start,
  type BridgeAnswer,
} from '../lib/extensions.ts'

const AGENT_TOOLS_KEY =
  '8f62b28601741e95513b05ee6a7b2b44de0680432d52c6d94de2139dec841264'

/** The wall clock of one backend call (`RunBounds::DEFAULT.wall_clock`, research R5). */
const WALL_CLOCK_MS = 10_000

// Spec 110, T057 (quickstart §4 steps 1 to 5): the backend of an extension is a WebAssembly
// component that the extension's page calls with `extension_backend_call`. A fresh instance serves
// every call, so two calls show no memory of each other (SC-005). A call that never returns ends
// within a second of the wall clock while the vault stays responsive: with the class `timeout`
// when it waits on the host, with `out_of_cpu` or `timeout` when it only computes (SC-002). A read of another extension's table asks the user in the extension's name, the call
// ends with the question, and the repeat after the answer works; denying ends it with the denial.
// The extension has no `backend` permission of its own: everything it may do, the page may do.
//
// Not here (quickstart §4 steps 6 to 9 and §4a, §4b): changing the extension while a call runs,
// web fetch, a picker answered late, shell and watch at vault close, the question at the last tab.

const call = (
  page: Parameters<typeof probeRequest>[0],
  extension: Parameters<typeof probeRequest>[1],
  operation: string,
  payload: unknown = null,
): Promise<BridgeAnswer> =>
  probeRequest(page, extension, 'extension_backend_call', {
    operation,
    payload,
  })

const classOf = (answer: BridgeAnswer): unknown =>
  (answer.error?.details as { class?: string } | undefined)?.class

scenario('extension-backend', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const device = group.device('anna/laptop')
  const page = device.page

  const backend = await install(page, fixture('e2e', 'backend-test'))
  await openFromLauncher(page, backend)
  await ctx.waitFor(
    'the extension page to be ready',
    () =>
      inFrame<boolean>(
        page,
        backend,
        `return document.documentElement.dataset.probeReady === '1'`,
      ).catch(() => false),
    { timeoutMs: 20_000 },
  )

  // Steps 1 to 3: the page calls the backend; a second call shows no memory of the first.
  const first = await call(page, backend, 'transform', { text: 'hello' })
  assert.equal(first.error, undefined, JSON.stringify(first))
  assert.deepEqual(first.result, {
    upper: 'HELLO',
    seen: 1,
  })
  const second = await call(page, backend, 'transform', { text: 'again' })
  assert.deepEqual(second.result, {
    upper: 'AGAIN',
    seen: 1,
  })
  ctx.step('two calls: both answered, the second without memory of the first')

  // An operation the component does not know ends as a failure of the backend, not a crash.
  const unknown = await call(page, backend, 'nope')
  assert.equal(classOf(unknown), 'backend_failure', JSON.stringify(unknown))
  ctx.step('an unknown operation ends with backend_failure')

  // Step 4: calls that never return. Each is started without waiting, so the scene can show that
  // the vault answers meanwhile, then read when it ends.
  const neverReturns = async (operation: string) => {
    await inFrame(
      page,
      backend,
      `window.loopEnded = 0
       window.probe
         .request('extension_backend_call', { operation: arguments[0], payload: null })
         .then((a) => { window.loopAnswer = JSON.parse(JSON.stringify(a)); window.loopEnded = Date.now() })
       window.loopStarted = Date.now()`,
      [operation],
    )
    unwrap('extension_list', await page.invoke('extension_list'))
    assert.equal(
      await inFrame<number>(page, backend, 'return window.loopEnded'),
      0,
      `the vault answered while the call "${operation}" was still running`,
    )
    const ended = await ctx.waitFor(
      `the call "${operation}" to end`,
      () =>
        inFrame<{ answer: BridgeAnswer; ms: number } | null>(
          page,
          backend,
          `return window.loopEnded
             ? { answer: window.loopAnswer, ms: window.loopEnded - window.loopStarted }
             : null`,
        ),
      { timeoutMs: WALL_CLOCK_MS + 5_000 },
    )
    assert.ok(ended)
    return ended
  }

  // `wait` reads the extension's storage in a loop, a database round trip each and little fuel:
  // the wall clock is the first bound, so the call ends with `timeout` within a second of it (SC-002).
  const waited = await neverReturns('wait')
  assert.equal(classOf(waited.answer), 'timeout', JSON.stringify(waited.answer))
  assert.ok(
    waited.ms >= WALL_CLOCK_MS - 500 && waited.ms <= WALL_CLOCK_MS + 1_000,
    `the call ended after ${waited.ms} ms, the wall clock is ${WALL_CLOCK_MS} ms`,
  )
  const after = await call(page, backend, 'transform', { text: 'still here' })
  assert.equal(
    after.error,
    undefined,
    'the backend serves calls after a timeout',
  )
  ctx.step(
    `a wait ends with timeout after ${waited.ms} ms; the next call works`,
  )

  // `loop` is pure computation: it burns its fuel in seconds, so it meets the fuel bound first
  // (`out_of_cpu`), or the wall clock on a device slow enough. Either way it ends, and not later.
  const looped = await neverReturns('loop')
  assert.ok(
    ['out_of_cpu', 'timeout'].includes(String(classOf(looped.answer))),
    JSON.stringify(looped.answer),
  )
  assert.ok(
    looped.ms <= WALL_CLOCK_MS + 1_000,
    `the loop ended after ${looped.ms} ms`,
  )
  const afterLoop = await call(page, backend, 'transform', { text: 'again' })
  assert.equal(
    afterLoop.error,
    undefined,
    'the backend serves calls after a loop',
  )
  ctx.step(
    `a loop ends with ${classOf(looped.answer)} after ${looped.ms} ms; the next call works`,
  )

  // Step 5: a table of another extension asks the user in the extension's name.
  const owner = await install(page, fixture('e2e', 'agent-tools'))
  await start(page, owner)
  const table = `${AGENT_TOOLS_KEY}__agent-tools__entries`
  const read = (on: typeof page) => call(on, backend, 'foreign', { table })

  const asked = await read(page)
  assert.equal(asked.error?.code, 1004, JSON.stringify(asked))
  // A prompt keeps the details of the permission question, the class is added to a denial only.
  assert.deepEqual(
    (asked.error?.details as { resourceType?: string; target?: string }).target,
    table,
    JSON.stringify(asked),
  )
  await page.waitForDisplayed('extension-permission-request', 10_000)
  const dialog = await page.exec<string>(
    `return document.querySelector('[role="dialog"]')?.textContent ?? ''`,
  )
  assert.ok(
    dialog.includes(backend.title),
    `the question names the extension "${backend.title}": ${dialog}`,
  )
  await page.click('extension-permission-deny')
  const denied = await read(page)
  assert.equal(denied.error?.code, 1002, JSON.stringify(denied))
  assert.equal(classOf(denied), 'permission_denied', JSON.stringify(denied))
  ctx.step(
    'the question names the extension; denying ends the call with the denial',
  )

  // A denial is stored: asked again only after it is removed in the settings, as for a frame.
  const views = unwrap<Array<{ id?: string; target: string }>>(
    'extension_permissions_list',
    await page.invoke('extension_permissions_list', {
      extensionId: backend.id,
    }),
  )
  const stored = views.find((v) => v.target === table)
  assert.ok(stored?.id, JSON.stringify(views))
  unwrap(
    'extension_permission_remove',
    await page.invoke('extension_permission_remove', {
      args: { extensionId: backend.id, permissionId: stored.id },
    }),
  )
  const askedAgain = await read(page)
  assert.equal(askedAgain.error?.code, 1004, JSON.stringify(askedAgain))
  await page.waitForDisplayed('extension-permission-request', 10_000)
  await page.click('extension-permission-allow')
  const repeated = await read(page)
  assert.equal(repeated.error, undefined, JSON.stringify(repeated))
  assert.deepEqual(repeated.result, { rows: 0 })
  ctx.step('allowed: the repeat of the call succeeds')
})
