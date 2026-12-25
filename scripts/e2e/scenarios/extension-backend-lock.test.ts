import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { PROCESS_END_LIMIT_MS } from '../lib/close-promises.ts'
import { deviceFiles } from '../lib/extension-files.ts'
import { createAndUnlock, openLauncher } from '../lib/flows.ts'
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

/** The process ids of the shells the application started itself. */
function shellsOf(pid: number): number[] {
  return execFileSync('ps', ['-A', '-o', 'pid=,ppid=,comm='], {
    encoding: 'utf8',
    // The system's `ps` does not run with the libraries of the Nix dev shell.
    env: { ...process.env, LD_LIBRARY_PATH: undefined },
  })
    .split('\n')
    .map((line) => line.trim().split(/\s+/))
    .filter(
      ([, parent, name]) =>
        Number(parent) === pid && /(^|\/)\w*sh$/.test(name!),
    )
    .map(([child]) => Number(child))
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0)
    return true
  } catch {
    return false
  }
}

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
  await page.press('lock-instance')
  const elapsedMs = await page.waitForEnd(PROCESS_END_LIMIT_MS)
  await ctx.waitFor(
    'the shell to be gone',
    () => shells.every((pid) => !alive(pid)),
    { timeoutMs: 2_000 },
  )
  ctx.step('the vault closed and the shell ended', `${elapsedMs} ms`)
})
