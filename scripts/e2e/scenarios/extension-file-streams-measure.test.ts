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
// in the running app the way the quickstart describes. Memory is the combined resident set size
// of the HaexVault process and its web view processes, sampled once a second from the start of the
// read to its end, minus the value at idle just before; per-process values are also reported. The probe reads 2 GiB in parts of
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

type Role = 'app' | 'web' | 'network' | 'gpu'

/** The resident memory of the app and of each of its web view processes, by role; not the driver. */
function processMemory(instance: Instance): Map<Role, number> {
  const memory = new Map<Role, number>()
  for (const process of findByMarker(instance.marker)) {
    const name = basename(process.exe ?? '')
    const role: Role | undefined =
      process.pid === instance.pid
        ? 'app'
        : name === 'WebKitWebProcess'
          ? 'web'
          : name === 'WebKitNetworkProcess'
            ? 'network'
            : name === 'WebKitGPUProcess'
              ? 'gpu'
              : undefined
    if (role) memory.set(role, (memory.get(role) ?? 0) + rss(process.pid))
  }
  return memory
}

const total = (memory: Map<Role, number>) =>
  [...memory.values()].reduce((sum, bytes) => sum + bytes, 0)

/** What each role grew from `idle` to `peak`, in MiB, as text. */
function breakdown(idle: Map<Role, number>, peak: Map<Role, number>): string {
  return [...peak.keys()]
    .map(
      (role) =>
        `${role} ${(((peak.get(role) ?? 0) - (idle.get(role) ?? 0)) / MIB).toFixed(1)}`,
    )
    .join(', ')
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
        await ctx.waitFor(
          'the stream permission to be recorded',
          () =>
            inFrame<boolean>(
              instance,
              probe,
              `const [path] = arguments
               return window.probe.events.some((event) =>
                 event.type === 'extension:permission-resolved' &&
                 event.data?.resourceType === 'filesystem' &&
                 event.data?.action === 'read' &&
                 event.data?.target === path &&
                 event.data?.decision === 'granted')`,
              [path],
            ).catch(() => false),
          { timeoutMs: 10_000 },
        )
        answer = await request()
      }
      assert.equal(answer.error, undefined, JSON.stringify(answer))
      return answer.result as { url: string; size: number }
    }

    // What fails is collected and judged at the end, so one run yields every number.
    const failures: string[] = []

    // SC-001: 2 GiB read in parts, and the memory of the app does not follow it. The same read is
    // run with parts of 8 MiB (the spec's measurement, judged) and of 1 MiB (only reported): if the
    // memory follows the size of the part, the web view's collector is what holds it, not the host.
    const expected = writeParts(files.path('big.bin'))
    const big = await open(files.path('big.bin'))
    assert.equal(big.size, PARTS * PART)

    async function measureRead(part: number, checksum: string | undefined) {
      await sleep(3000)
      const samples: Array<Map<Role, number>> = []
      for (let i = 0; i < 3; i += 1) {
        await sleep(500)
        samples.push(processMemory(instance))
      }
      const idle = samples.reduce((least, one) =>
        total(one) < total(least) ? one : least,
      )
      await inFrame(
        instance,
        probe,
        `const [url, size, part] = arguments
         window.streamRead = { done: false, error: null, parts: 0, digest: null }
         ;(async () => {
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
        [big.url, big.size, part],
      )
      const peak = new Map(idle)
      let peakTotal = total(idle)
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
        const now = processMemory(instance)
        peakTotal = Math.max(peakTotal, total(now))
        for (const [role, bytes] of now)
          peak.set(role, Math.max(peak.get(role) ?? 0, bytes))
        if (state.done) {
          if (state.error !== null)
            failures.push(
              `the ${part / MIB} MiB stream read failed: ${state.error}`,
            )
          else if (checksum !== undefined && state.digest !== checksum)
            failures.push(
              `the checksum of the ${part / MIB} MiB read did not match`,
            )
          break
        }
        assert.ok(Date.now() - started < 600_000, 'the read ended in time')
        await sleep(500)
      }
      return {
        growth: peakTotal - total(idle),
        app: (peak.get('app') ?? 0) - (idle.get('app') ?? 0),
        idle: total(idle),
        detail: breakdown(idle, peak),
        seconds: (Date.now() - started) / 1000,
      }
    }

    const eight = await measureRead(PART, expected)
    ctx.step(
      `2 GiB in parts of 8 MiB: all processes grew by ${(eight.growth / MIB).toFixed(1)} MiB over ${(eight.idle / MIB).toFixed(0)} MiB idle (judged, limit ${MEMORY_BUDGET / MIB}); app process grew by ${(eight.app / MIB).toFixed(1)} MiB; by role, each at its own peak: ${eight.detail}; ${eight.seconds.toFixed(1)} s`,
    )
    // SC-001 measures the app and its web view together; per-process peaks above help locate growth.
    if (eight.growth >= MEMORY_BUDGET)
      failures.push(
        `all processes grew by ${(eight.growth / MIB).toFixed(1)} MiB, the limit is ${MEMORY_BUDGET / MIB} MiB`,
      )
    const one = await measureRead(MIB, undefined)
    ctx.step(
      `2 GiB in parts of 1 MiB (reported only): all processes grew by ${(one.growth / MIB).toFixed(1)} MiB over ${(one.idle / MIB).toFixed(0)} MiB idle; app process by ${(one.app / MIB).toFixed(1)} MiB; by role: ${one.detail}; ${one.seconds.toFixed(1)} s`,
    )

    // SC-002: a video of 1 GB starts fast, and a jump to the middle too.
    const size = writeLargeVideo(files.path('large.mp4'))
    const video = await open(files.path('large.mp4'))
    assert.equal(video.size, size)
    const playAndJump = async (streamUrl: string) => {
      let settled = false
      const playback = inFrame<{
        start: number
        jump: number
        marks: string
        probe: number
      }>(
        instance,
        probe,
        `const [url] = arguments
       const wait = (label, element, events, accept) => new Promise((resolve, reject) => {
         const timer = setTimeout(() => reject(new Error('no ' + label + ' (' + events.join('/') + '); paused ' + element.paused + ', ended ' + element.ended + ', time ' + element.currentTime + ', ready ' + element.readyState + ', error ' + (element.error && element.error.code))), 15000)
         const done = () => { clearTimeout(timer); events.forEach((e) => element.removeEventListener(e, check)); resolve(performance.now()) }
         const check = () => { if (!accept || accept()) done() }
         events.forEach((e) => element.addEventListener(e, check))
       })
       return (async () => {
         const video = document.createElement('video')
         video.muted = true
         video.loop = true
         document.body.append(video)
         const playing = wait('first playing', video, ['playing'])
         const t0 = performance.now()
         video.src = url
         video.play()
         const start = (await playing) - t0
         await wait('metadata', video, ['timeupdate'], () => Number.isFinite(video.duration) && video.currentTime > 0)
         const target = video.duration / 2
         const t1 = performance.now()
         // Where the time of the jump goes: the first time of each event after the jump starts, and how fast
         // the host answers a small range request while the video seeks.
         const marks = []
         const seen = new Set()
         for (const name of ['seeking', 'seeked', 'waiting', 'stalled', 'progress', 'loadeddata', 'canplay', 'canplaythrough', 'playing', 'timeupdate']) {
           video.addEventListener(name, () => {
             if (seen.has(name)) return
             seen.add(name)
             marks.push(name + ' ' + (performance.now() - t1).toFixed(0) + ' ms (t ' + video.currentTime.toFixed(2) + ', ready ' + video.readyState + ')')
           })
         }
         const probeStart = performance.now()
         const probeResponse = (async () => {
           const response = await fetch(url, { headers: { Range: 'bytes=0-65535' } })
           const contentRange = response.headers.get('content-range')
           if (response.status !== 206 || !contentRange?.startsWith('bytes 0-65535/')) {
             await response.body?.cancel()
             throw new Error('range probe expected bytes 0-65535, got ' + response.status + ' (' + contentRange + ')')
           }
           const reader = response.body?.getReader()
           if (!reader) throw new Error('range probe returned no body')
           let bytes = 0
           for (;;) {
             const chunk = await reader.read()
             if (chunk.done) break
             bytes += chunk.value.byteLength
             if (bytes > 65536) {
               await reader.cancel()
               throw new Error('range probe returned more than 64 KiB')
             }
           }
           if (bytes !== 65536) throw new Error('range probe returned ' + bytes + ' bytes')
           return performance.now() - probeStart
         })()
         // Playing again after the jump: seeked, not seeking, enough data, not paused, and the position moving. A
         // seek that is quick never fires the playing event (it only follows a wait), so that event alone cannot say it.
         const jump = await new Promise((resolve, reject) => {
           let baseline = null
           const check = () => {
             if (baseline === null || video.seeking || video.paused || video.readyState < 3) return
             if (video.currentTime > baseline + 0.02) done(performance.now() - t1)
           }
           const timer = setTimeout(() => fail(new Error('no playback after the jump; paused ' + video.paused + ', seeking ' + video.seeking + ', ready ' + video.readyState + ', time ' + video.currentTime + ', target ' + target + '; ' + marks.join('; '))), 15000)
           const poll = setInterval(check, 50)
           const stop = () => { clearTimeout(timer); clearInterval(poll); video.removeEventListener('seeked', onSeeked) }
           const done = (value) => { stop(); resolve(value) }
           const fail = (error) => { stop(); reject(error) }
           const onSeeked = () => { if (!video.seeking && Math.abs(video.currentTime - target) < 1) baseline = video.currentTime }
           video.addEventListener('seeked', onSeeked)
           video.currentTime = target
           video.play()
         })
         const probe = await probeResponse
         video.remove()
         return { start, jump, marks: marks.join('; '), probe }
       })()`,
        [streamUrl],
      ).finally(() => {
        settled = true
      })
      // The host seen from outside the web view while the frame plays and jumps: a small range request every
      // 300 ms from this process. If these answer in milliseconds while the frame's own request waits, the
      // time is spent in the web view, not in the host.
      const outside: number[] = []
      while (!settled) {
        const sent = Date.now()
        const response = await fetch(streamUrl, {
          headers: { Range: 'bytes=0-65535' },
        })
        await response.arrayBuffer()
        outside.push(Date.now() - sent)
        await sleep(300)
      }
      const timing = await playback
      return { timing, outside }
    }
    // The same jump on the small film itself, as a control: if it stalls just as long, the stall does not come
    // from the size of the file or from the host.
    copyFileSync(FILM, files.path('small.mp4'))
    const small = await open(files.path('small.mp4'))
    try {
      const control = await playAndJump(small.url)
      ctx.step(
        `control, the small film: starts in ${control.timing.start.toFixed(0)} ms, jump in ${control.timing.jump.toFixed(0)} ms; events: ${control.timing.marks}; slowest of ${control.outside.length} requests from outside ${Math.max(0, ...control.outside)} ms`,
      )
    } catch (error) {
      ctx.step(`control, the small film, failed: ${String(error)}`)
    }
    const { timing, outside } = await playAndJump(video.url)
    const slowest = Math.max(0, ...outside)
    ctx.step(
      `1 GB video: starts in ${timing.start.toFixed(0)} ms (limit ${START_MS}), jump to the middle in ${timing.jump.toFixed(0)} ms (limit ${JUMP_MS}); the host answered a 64 KiB range during the jump in ${timing.probe.toFixed(0)} ms; events after the jump started: ${timing.marks}; from outside the web view the slowest of ${outside.length} requests took ${slowest} ms`,
    )
    if (timing.start >= START_MS)
      failures.push(`the video started in ${timing.start.toFixed(0)} ms`)
    if (timing.jump >= JUMP_MS)
      failures.push(`the jump took ${timing.jump.toFixed(0)} ms`)
    assert.equal(failures.length, 0, failures.join('; '))
  },
)
