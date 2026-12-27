import assert from 'node:assert/strict'
import { PROCESS_END_LIMIT_MS } from '../lib/close-promises.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import { createAndUnlock, openLauncher } from '../lib/flows.ts'
import { pidAlive, shellsOf } from '../lib/platform/child-shells.ts'
import { scenario } from '../lib/scenario.ts'
import {
  fixture,
  install,
  openFromLauncher,
  probeRequest,
} from '../lib/extensions.ts'
import { ready, startCall, untilAllowed } from '../lib/extension-backend.ts'

// Spec 110, T057 part 3 (quickstart §4 step 9, research R14): locking the vault while a backend's
// shell, its folder watch and one of its calls run ends all of them, asks nothing, and the vault
// finishes closing within the close promise of spec 013.

scenario('extension-backend-lock', { timeoutMs: 240_000 }, async (ctx) => {
  const page = await ctx.startInstance()
  await createAndUnlock(page, { name: 'e2e-backend-lock' })
  const files = deviceFiles()
  const backend = await install(page, fixture('e2e', 'backend-test'))
  await openFromLauncher(page, backend)
  await ready(page, backend)

  const started = await untilAllowed(page, () =>
    probeRequest(page, backend, 'extension_backend_call', {
      operation: 'activity',
      payload: { folder: files.folder },
    }),
  )
  assert.equal(started.error, undefined, JSON.stringify(started))
  const shells = shellsOf(page.pid)
  assert.equal(shells.length, 1, 'the shell of the backend runs')
  await startCall(page, backend)
  ctx.step('a shell, a folder watch and a call of the backend run')

  await openLauncher(page)
  // The close promise runs from the press, not from when the click's answer arrived.
  const pressedAt = await page.press('lock-instance')
  await page.waitForEnd(PROCESS_END_LIMIT_MS - (Date.now() - pressedAt))
  const elapsedMs = Date.now() - pressedAt
  assert.ok(
    elapsedMs <= PROCESS_END_LIMIT_MS,
    `the vault closed within the limit, took ${elapsedMs} ms`,
  )
  await ctx.waitFor(
    'the shell to be gone',
    () => shells.every((pid) => !pidAlive(pid)),
    { timeoutMs: 2_000 },
  )
  ctx.step('the vault closed and the shell ended', `${elapsedMs} ms`)
})
