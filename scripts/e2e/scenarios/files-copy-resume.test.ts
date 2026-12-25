import assert from 'node:assert/strict'
import { createHash, randomBytes } from 'node:crypto'
import { deviceFiles } from '../lib/platform/device-files.ts'
import { unwrap } from '../lib/flows.ts'
import { scenario } from '../lib/scenario.ts'
import { runAction } from '../lib/settings.ts'
import type { RunningDevice } from '../lib/platform/host.ts'
import type { Page } from '../lib/storage-files.ts'

// Spec 125 US3 (quickstart step 6, SC-004): the phone copies a file from the laptop, the laptop goes
// away in the middle, the transfer bar says that it waits for it, and the copy goes on by itself and
// ends with the right bytes once the laptop is back. US4 (T032): the phone locks its vault in the middle
// of a second copy; opened again, it lists the copy and goes on with it where it stopped. In an Android
// run the phone is the emulator.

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
  const series = randomBytes(SIZE)
  laptopFiles.write('serie.mp4', series)

  const group = await ctx.group({
    users: { anna: ['laptop', 'phone'] },
    irohRelay: true,
  })
  const laptop = group.device('anna/laptop')
  const phoneDevice = group.device('anna/phone')
  const phone = phoneDevice.page

  const phoneFiles = deviceFiles('haex-copy-resume-phone-')
  ctx.onTeardown(() => phoneFiles.remove())
  phoneFiles.ensureFolder()

  let laptopId = ''
  const filesOpenAndLaptopReached = async (page: RunningDevice) => {
    await ctx.waitFor(
      'the phone to reach the laptop',
      async () => {
        const { devices } = unwrap<Sources>(
          'files_sources',
          await page.invoke('files_sources'),
        )
        const found = devices.find((device) => device.state === 'reachable')
        laptopId = found?.id ?? laptopId
        return found !== undefined
      },
      { timeoutMs: REACHED_MS },
    )
    await runAction(page, 'wm.app.open', {
      appId: 'system.files',
      at: `/device?p=${encodeURIComponent(phoneFiles.folder)}`,
    })
    await ctx.waitFor(
      'the file browser to hold its transfers',
      async () => await page.exec<boolean>(`return !!${TRANSFERS}`),
    )
  }
  // Paused in the same call, so that the copy is not through before the test acts.
  const startPaused = async (page: RunningDevice, name: string) => {
    await page.exec(
      `const store = ${TRANSFERS};
       const started = store.startAsync('copy', arguments[0], arguments[1], arguments[2], 'e2e');
       const key = store.transfers.at(-1).key;
       return store.pauseAsync(key, true).then(() => started).then(() => true)`,
      [
        { kind: 'storage', storageId: laptopId },
        [laptopFiles.path(name)],
        { source: { kind: 'device' }, path: phoneFiles.folder },
      ],
    )
    await ctx.waitFor(
      'the copy to pause',
      async () => (await transfers(page))[0]?.state === 'paused',
    )
  }

  await filesOpenAndLaptopReached(phone)
  await startPaused(phone, 'film.mp4')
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

  await startPaused(phone, 'serie.mp4')
  // The pause may come before the first byte; then it runs for another moment.
  await ctx.waitFor('the paused copy to have some bytes', async () => {
    const [copy] = await transfers(phone)
    assert.ok(copy, 'the copy was through before it could be paused')
    if (copy.state === 'paused' && (copy.progress?.bytesDone ?? 0) > 0)
      return true
    await phone.exec(
      `const store = ${TRANSFERS};
       return store.pauseAsync(arguments[0], false)
         .then(() => store.pauseAsync(arguments[0], true)).then(() => true)`,
      [copy.key],
    )
    return false
  })
  await phoneDevice.lock()
  assert.ok(
    !phoneFiles.files().includes('serie.mp4'),
    'nothing under the final name while the vault is closed (FR-014)',
  )
  await phoneDevice.start()
  const opened = phoneDevice.page
  await filesOpenAndLaptopReached(opened)
  await opened.waitForDisplayed('files-interrupted')
  const [left] = await opened.exec<{ name: string; bytesDone: number }[]>(
    `return JSON.parse(JSON.stringify(${TRANSFERS}.interrupted))`,
  )
  assert.equal(left?.name, 'serie.mp4')
  assert.ok(
    left.bytesDone > 0 && left.bytesDone < SIZE,
    `the copy stopped in the middle, at ${left.bytesDone}`,
  )
  ctx.step(`the opened vault lists the copy at ${left.bytesDone} bytes`)

  // The lowest progress and the note of a new start show whether bytes were read again.
  await opened.exec(
    `const store = ${TRANSFERS};
     const seen = (window.__copySeen = { least: null, restarted: false });
     store.$subscribe(() => {
       const [copy] = store.transfers;
       const done = copy?.progress?.bytesDone;
       if (copy?.restarted) seen.restarted = true;
       if (done !== undefined) seen.least = Math.min(seen.least ?? done, done);
     }, { flush: 'sync', detached: true });
     return true`,
  )
  await opened.press('files-interrupted-continue')
  await ctx.waitFor(
    'the continued copy to end',
    async () => {
      const [copy] = await transfers(opened)
      assert.equal(copy?.error ?? null, null, 'the continued copy failed')
      return copy === undefined && phoneFiles.files().includes('serie.mp4')
    },
    { timeoutMs: REST_MS },
  )
  const { least, restarted } = await opened.exec<{
    least: number | null
    restarted: boolean
  }>(`return window.__copySeen`)
  assert.equal(restarted, false, 'the continued copy started over')
  assert.ok(
    least !== null && least >= left.bytesDone,
    `it went on at ${least}, not at ${left.bytesDone}`,
  )
  assert.equal(sha256(phoneFiles.readBytes('serie.mp4')), sha256(series))
  assert.deepEqual(
    phoneFiles.files().sort(),
    ['film.mp4', 'serie.mp4'],
    'no part file is left',
  )
})
