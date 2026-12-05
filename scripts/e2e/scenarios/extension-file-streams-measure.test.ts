import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import {
  closeSync,
  copyFileSync,
  openSync,
  readFileSync,
  writeSync,
} from 'node:fs'
import { basename } from 'node:path'
import { fileURLToPath } from 'node:url'
import { deviceFiles } from '../lib/extension-files.ts'
import { createAndUnlock } from '../lib/flows.ts'
import { findByMarker } from '../lib/processes.ts'
import { scenario } from '../lib/scenario.ts'
import type { Instance } from '../lib/instance.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
} from '../lib/extensions.ts'

// Spec 109, T025 and T028 (quickstart §3, SC-001, SC-002): the numbers the spec promises, measured
// in the running app the way the quickstart describes. Memory is the resident set size of the
// HaexVault process and of its web view processes together, sampled once a second from the start
// of the read to its end, minus the value at idle just before; the probe reads 2 GiB in parts of
// 8 MiB, hashes each part and drops it. A video starts when `playing` fires, counted from the
// assignment of `src`; a jump counts from the assignment to `currentTime` to the next `playing`
// after `seeked`. The video file is the test film followed by a free box that makes it 1 GB: a
// player ignores the box, so the start shows that the host does not read the file as a whole, and
// the jump goes to the middle of the film's own timeline. Linux only; the numbers go into the
// step names of the timeline.

const MIB = 1024 * 1024
const PART = 8 * MIB
const PARTS = 256
const MEMORY_BUDGET = 64 * MIB
const START_MS = 2000
const JUMP_MS = 1000

const FILM = fileURLToPath(
  new URL('../../../src-tauri/tests/fixtures/files/film.mp4', import.meta.url),
)

/** Resident memory of a process in bytes, 0 once it is gone. */
function rss(pid: number): number {
  try {
    const status = readFileSync(`/proc/${pid}/status`, 'utf8')
    return Number(/^VmRSS:\s+(\d+) kB/m.exec(status)?.[1] ?? 0) * 1024
  } catch {
    return 0
  }
}

/** The app and its web view processes of this instance; not the driver or other tools. */
function appMemory(instance: Instance): number {
  return findByMarker(instance.marker)
    .filter(
      (process) =>
        process.pid === instance.pid ||
        /^WebKit(Web|Network|GPU)Process$/.test(basename(process.exe ?? '')),
    )
    .reduce((sum, process) => sum + rss(process.pid), 0)
}

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** A file of `PARTS` parts that tells each part where it is; returns the digest of the digests. */
function writeParts(path: string): string {
  const part = Buffer.alloc(PART).fill(
    Buffer.from(Array.from({ length: 251 }, (_, i) => i)),
  )
  const digests: Buffer[] = []
  const fd = openSync(path, 'w')
  try {
    for (let index = 0; index < PARTS; index += 1) {
      part.writeUInt32LE(index, 0)
      digests.push(createHash('sha256').update(part).digest())
      writeSync(fd, part)
    }
  } finally {
    closeSync(fd)
  }
  return createHash('sha256').update(Buffer.concat(digests)).digest('hex')
}

/** The test film followed by a free box, 1 GB in all. */
function writeLargeVideo(path: string): number {
  copyFileSync(FILM, path)
  const film = readFileSync(FILM).length
  const total = 1024 * MIB
  const box = Buffer.alloc(8)
  box.writeUInt32BE(total - film, 0)
  box.write('free', 4, 'latin1')
  const fd = openSync(path, 'a')
  try {
    writeSync(fd, box)
    const zeros = Buffer.alloc(MIB)
    for (let left = total - film - 8; left > 0; left -= zeros.length) {
      writeSync(fd, zeros, 0, Math.min(left, zeros.length))
    }
  } finally {
    closeSync(fd)
  }
  return total
}

scenario(
  'extension-file-streams-measure',
  { timeoutMs: 900_000 },
  async (ctx) => {
    const instance = await ctx.startInstance()
    await createAndUnlock(instance, { name: 'streams-vault' })
    const files = deviceFiles('haex-ext-measure-')
    ctx.onTeardown(() => files.remove())
    files.ensureFolder()

    const probe = await install(instance, fixture('e2e', 'probe'))
    await openFromLauncher(instance, probe)
    await ctx.waitFor(
      'the probe to be ready',
      () =>
        inFrame<boolean>(
          instance,
          probe,
          `return document.documentElement.dataset.probeReady === '1'`,
        ).catch(() => false),
      { timeoutMs: 20_000 },
    )

    async function open(path: string) {
      const request = () =>
        probeRequest(instance, probe, 'extension_filesystem_open_stream', {
          path,
        })
      let answer = await request()
      if (answer.error?.code === 1004) {
        await instance.waitForDisplayed('extension-permission-request', 10_000)
        await instance.click('extension-permission-allow')
        answer = await request()
      }
      assert.equal(answer.error, undefined, JSON.stringify(answer))
      return answer.result as { url: string; size: number }
    }

    // SC-001: 2 GiB read in parts, and the memory of the app does not follow it.
    const expected = writeParts(files.path('big.bin'))
    const big = await open(files.path('big.bin'))
    assert.equal(big.size, PARTS * PART)
    await sleep(2000)
    const idle = Math.min(
      ...(await Promise.all(
        [0, 1, 2].map(async () => {
          await sleep(500)
          return appMemory(instance)
        }),
      )),
    )
    await inFrame(
      instance,
      probe,
      `const [url, size] = arguments
       window.streamRead = { done: false, error: null, parts: 0, digest: null }
       ;(async () => {
         const part = ${PART}
         const digests = []
         for (let offset = 0; offset < size; offset += part) {
           const end = Math.min(offset + part, size) - 1
           const response = await fetch(url, { headers: { Range: 'bytes=' + offset + '-' + end } })
           if (response.status !== 206) throw new Error('status ' + response.status)
           const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', await response.arrayBuffer()))
           for (const byte of hash) digests.push(byte)
           window.streamRead.parts += 1
         }
         const all = new Uint8Array(await crypto.subtle.digest('SHA-256', Uint8Array.from(digests)))
         window.streamRead.digest = Array.from(all).map((b) => b.toString(16).padStart(2, '0')).join('')
         window.streamRead.done = true
       })().catch((error) => { window.streamRead.error = String(error); window.streamRead.done = true })`,
      [big.url, big.size],
    )
    let peak = idle
    const started = Date.now()
    for (;;) {
      const state = await inFrame<{
        done: boolean
        error: string | null
        digest: string | null
      }>(
        instance,
        probe,
        `return JSON.parse(JSON.stringify(window.streamRead))`,
      )
      peak = Math.max(peak, appMemory(instance))
      if (state.done) {
        assert.equal(state.error, null)
        assert.equal(state.digest, expected, 'the checksum of what was read')
        break
      }
      assert.ok(Date.now() - started < 600_000, 'the read ended in time')
      await sleep(1000)
    }
    const growth = peak - idle
    ctx.step(
      `2 GiB read in parts: memory grew by ${(growth / MIB).toFixed(1)} MiB over ${(idle / MIB).toFixed(0)} MiB idle (limit ${MEMORY_BUDGET / MIB}), ${((Date.now() - started) / 1000).toFixed(1)} s`,
    )
    assert.ok(
      growth < MEMORY_BUDGET,
      `the memory grew by ${(growth / MIB).toFixed(1)} MiB, the limit is ${MEMORY_BUDGET / MIB} MiB`,
    )

    // SC-002: a video of 1 GB starts fast, and a jump to the middle too.
    const size = writeLargeVideo(files.path('large.mp4'))
    const video = await open(files.path('large.mp4'))
    assert.equal(video.size, size)
    const timing = await inFrame<{ start: number; jump: number }>(
      instance,
      probe,
      `const [url] = arguments
       const once = (element, event) => new Promise((resolve, reject) => {
         const timer = setTimeout(() => reject(new Error('no ' + event)), 15000)
         element.addEventListener(event, () => { clearTimeout(timer); resolve(performance.now()) }, { once: true })
       })
       return (async () => {
         const video = document.createElement('video')
         video.muted = true
         document.body.append(video)
         const playing = once(video, 'playing')
         const t0 = performance.now()
         video.src = url
         video.play()
         const start = (await playing) - t0
         const seeked = once(video, 'seeked')
         const t1 = performance.now()
         video.currentTime = video.duration / 2
         await seeked
         const resumed = await once(video, 'playing')
         video.remove()
         return { start, jump: resumed - t1 }
       })()`,
      [video.url],
    )
    ctx.step(
      `1 GB video: starts in ${timing.start.toFixed(0)} ms (limit ${START_MS}), jump to the middle in ${timing.jump.toFixed(0)} ms (limit ${JUMP_MS})`,
    )
    assert.ok(
      timing.start < START_MS,
      `the video started in ${timing.start} ms`,
    )
    assert.ok(timing.jump < JUMP_MS, `the jump took ${timing.jump} ms`)
  },
)
