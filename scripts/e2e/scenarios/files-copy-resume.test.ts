import assert from 'node:assert/strict'
import { createHash, randomBytes } from 'node:crypto'
import { deviceFiles } from '../lib/platform/device-files.ts'
import { unwrap } from '../lib/flows.ts'
import { scenario } from '../lib/scenario.ts'
import { runAction } from '../lib/settings.ts'
import type { Page } from '../lib/storage-files.ts'

// Spec 125 US3 (quickstart step 6, SC-004): the phone copies a file from the laptop, the laptop goes
// away in the middle, the transfer bar says that it waits for it, and the copy goes on by itself and
// ends with the right bytes once the laptop is back. In an Android run the phone is the emulator.

const REACHED_MS = 90_000
/** A connection without an answer counts as lost after 30 seconds. */
const NOTICED_MS = 60_000
/** SC-004. */
const CONTINUED_MS = 30_000
/** For the rest of the file after that. */
const REST_MS = 60_000
const SIZE = 96 * 1024 * 1024

type Sources = { devices: { id: string; state: string }[] }
type View = {
  key: number
  state: string
  restarted: boolean
  error: { code: string } | null
  progress: { bytesDone: number; bytesTotal: number } | null
}

const sha256 = (bytes: Uint8Array) =>
  createHash('sha256').update(bytes).digest('hex')

const TRANSFERS = `document.querySelector('#__nuxt').__vue_app__.config.globalProperties.$pinia._s.get('filesTransfers')`

const transfers = (page: Page) =>
  page.exec<View[]>(`return JSON.parse(JSON.stringify(${TRANSFERS}.transfers))`)

scenario('files-copy-resume', { timeoutMs: 600_000 }, async (ctx) => {
  // The laptop always runs on Linux: its files are host files. Written before the devices start: a
  // file changed in the last three seconds has no version yet, and its copy would start over.
  const laptopFiles = deviceFiles('haex-copy-resume-laptop-', {
    E2E_PLATFORM: 'linux',
  })
  ctx.onTeardown(() => laptopFiles.remove())
  const film = randomBytes(SIZE)
  laptopFiles.write('film.mp4', film)

  const group = await ctx.group({
    users: { anna: ['laptop', 'phone'] },
    irohRelay: true,
  })
  const laptop = group.device('anna/laptop')
  const phone = group.device('anna/phone').page

  const phoneFiles = deviceFiles('haex-copy-resume-phone-')
  ctx.onTeardown(() => phoneFiles.remove())
  phoneFiles.ensureFolder()

  let laptopId = ''
  const laptopReachable = async () => {
    const { devices } = unwrap<Sources>(
      'files_sources',
      await phone.invoke('files_sources'),
    )
    const found = devices.find((device) => device.state === 'reachable')
    laptopId = found?.id ?? laptopId
    return found !== undefined
  }
  await ctx.waitFor('the phone to reach the laptop', laptopReachable, {
    timeoutMs: REACHED_MS,
  })

  await runAction(phone, 'wm.app.open', {
    appId: 'system.files',
    at: `/device?p=${encodeURIComponent(phoneFiles.folder)}`,
  })
  await ctx.waitFor(
    'the file browser to hold its transfers',
    async () => await phone.exec<boolean>(`return !!${TRANSFERS}`),
  )
  // Paused in the same call, so that the laptop goes away before the copy is through.
  await phone.exec(
    `const store = ${TRANSFERS};
     const started = store.startAsync('copy', arguments[0], arguments[1], arguments[2], 'e2e');
     const key = store.transfers.at(-1).key;
     return store.pauseAsync(key, true).then(() => started).then(() => true)`,
    [
      { kind: 'storage', storageId: laptopId },
      [laptopFiles.path('film.mp4')],
      { source: { kind: 'device' }, path: phoneFiles.folder },
    ],
  )
  await ctx.waitFor(
    'the copy to pause',
    async () => (await transfers(phone))[0]?.state === 'paused',
  )
  await laptop.kill()
  const [paused] = await transfers(phone)
  assert.ok(paused, 'the paused copy is in the bar')
  await phone.exec(
    `return ${TRANSFERS}.pauseAsync(arguments[0], false).then(() => true)`,
    [paused.key],
  )
  await phone.waitForDisplayed('files-transfer-waiting', NOTICED_MS)
  const [waiting] = await transfers(phone)
  const done = waiting?.progress?.bytesDone ?? 0
  assert.ok(
    done > 0 && done < SIZE,
    `the copy stopped in the middle, at ${done}`,
  )
  assert.ok(
    !phoneFiles.files().includes('film.mp4'),
    'nothing under the final name while it waits (FR-014)',
  )
  ctx.step('the copy waits for the laptop')

  // The bar forgets a copy that ended, so the page notes every change before the next poll.
  await phone.exec(
    `const store = ${TRANSFERS};
     const seen = (window.__copySeen = { wentOn: false, restarted: false });
     store.$subscribe(() => {
       const [copy] = store.transfers;
       if (copy?.restarted) seen.restarted = true;
       if (!copy || copy.progress?.bytesDone > arguments[0]) seen.wentOn = true;
     }, { flush: 'sync', detached: true });
     return true`,
    [done],
  )
  const seen = () =>
    phone.exec<{ wentOn: boolean; restarted: boolean }>(
      `return window.__copySeen`,
    )

  await laptop.start()
  const backAt = Date.now()
  await ctx.waitFor(
    'the copy to go on by itself',
    async () => (await seen()).wentOn,
    { timeoutMs: CONTINUED_MS },
  )
  ctx.step(`the copy went on ${Date.now() - backAt} ms after the start`)
  await ctx.waitFor(
    'the copy to end',
    async () => {
      const [left] = await transfers(phone)
      assert.equal(left?.error ?? null, null, 'the copy failed')
      return left === undefined
    },
    { timeoutMs: REST_MS },
  )
  assert.equal((await seen()).restarted, false, 'the copy started over')
  ctx.step(`the copy ended ${Date.now() - backAt} ms after the laptop was back`)
  assert.equal(sha256(phoneFiles.readBytes('film.mp4')), sha256(film))
  assert.deepEqual(phoneFiles.files(), ['film.mp4'], 'no part file is left')
})
