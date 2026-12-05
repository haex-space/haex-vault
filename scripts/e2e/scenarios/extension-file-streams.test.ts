import assert from 'node:assert/strict'
import { createHash, randomUUID } from 'node:crypto'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { fileURLToPath } from 'node:url'
import { deviceFiles } from '../lib/extension-files.ts'
import { scenario } from '../lib/scenario.ts'
import type { FlowInstance } from '../lib/flows.ts'
import type { Page } from '../lib/page.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
  type InstalledExtension,
} from '../lib/extensions.ts'

// Spec 109, T024 and T027 (quickstart §4): a file of the device streams to the probe through an
// address on the local media server. The probe reads ranges with `fetch` and plays a video in a
// `<video>`, a closed stream and a reloaded frame make the address answer `404`, the frame's policy
// lets it reach nothing but its own extension's part of the server, and a 100 MB file loaded in
// parts into one buffer has the hash it has on disk (SC-006). A phone has no free paths, so Android
// is covered by `android-not-available` instead.

type Instance = Page & FlowInstance

interface Stream {
  streamId: string
  url: string
  size: number
  mimeType: string
}

const FILM = fileURLToPath(
  new URL('../../../src-tauri/tests/fixtures/files/film.mp4', import.meta.url),
)

/** `size` bytes of a pattern that does not repeat within a part: every byte tells where it is. */
function content(size: number): Buffer {
  const pattern = Buffer.from(Array.from({ length: 251 }, (_, i) => i))
  return Buffer.alloc(size).fill(pattern)
}

const sha256 = (data: Uint8Array) =>
  createHash('sha256').update(data).digest('hex')

async function allow(page: Instance) {
  await page.waitForDisplayed('extension-permission-request', 10_000)
  await page.click('extension-permission-allow')
}

scenario('extension-file-streams', { timeoutMs: 480_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  const files = deviceFiles('haex-ext-streams-')
  ctx.onTeardown(() => files.remove())
  const data = content(1024 * 1024)
  files.write('data.bin', data)
  files.copyIn('film.mp4', FILM)

  const probe: InstalledExtension = await install(page, fixture('e2e', 'probe'))
  await openFromLauncher(page, probe)
  const ready = () =>
    ctx.waitFor(
      'the probe to be ready',
      () =>
        inFrame<boolean>(
          page,
          probe,
          `return document.documentElement.dataset.probeReady === '1'`,
        ).catch(() => false),
      { timeoutMs: 20_000 },
    )
  await ready()

  /** Opens a stream; a first open asks the person, and the answer is allowed once. */
  async function open(path: string): Promise<Stream> {
    const request = () =>
      probeRequest(page, probe, 'extension_filesystem_open_stream', { path })
    let answer = await request()
    if (answer.error?.code === 1004) {
      await allow(page)
      await ctx.waitFor(
        'the stream permission to be recorded',
        () =>
          inFrame<boolean>(
            page,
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
    return answer.result as Stream
  }

  /** What the frame gets for `url` with `range`: the status and the bytes read as hex. */
  const read = (url: string, range?: string) =>
    inFrame<{ status: number; hex: string }>(
      page,
      probe,
      `const [url, range] = arguments
       return fetch(url, range ? { headers: { Range: range } } : {}).then(async (r) => ({
         status: r.status,
         hex: Array.from(new Uint8Array(await r.arrayBuffer()))
           .map((b) => b.toString(16).padStart(2, '0')).join(''),
       }))`,
      [url, range],
    )

  const status = async (url: string) => (await read(url)).status

  const stream = await open(files.path('data.bin'))
  assert.equal(stream.size, data.length)
  assert.equal(stream.mimeType, 'application/octet-stream')
  assert.ok(
    stream.url.endsWith(`/${probe.id}/${stream.streamId}`),
    `the address carries the extension's id: ${stream.url}`,
  )
  ctx.step('the file opened as a stream: its size, type and an address')

  const last = await read(
    stream.url,
    `bytes=${data.length - 4096}-${data.length - 1}`,
  )
  assert.equal(last.status, 206)
  assert.equal(last.hex, data.subarray(data.length - 4096).toString('hex'))
  const first = await read(stream.url, 'bytes=0-4095')
  assert.equal(first.status, 206)
  assert.equal(first.hex, data.subarray(0, 4096).toString('hex'))
  ctx.step('the last and the first 4 KiB came through the address')

  // The frame's policy names only its own extension's part of the server (FR-004, FR-009).
  const blocked = (target: string) =>
    inFrame<string>(
      page,
      probe,
      `return fetch(arguments[0]).then(() => 'reached', (e) => 'blocked: ' + e)`,
      [target],
    )
  let hits = 0
  const other = createServer((_, response) => {
    hits += 1
    response.writeHead(200, { 'access-control-allow-origin': '*' })
    response.end('x')
  })
  await new Promise<void>((resolve) => other.listen(0, '127.0.0.1', resolve))
  ctx.onTeardown(() => void other.close())
  const elsewhere = `http://127.0.0.1:${(other.address() as AddressInfo).port}/`
  const { origin } = new URL(stream.url)
  for (const [what, target] of [
    ['another local listener', elsewhere],
    [
      'the token under another extension',
      `${origin}/${randomUUID()}/${stream.streamId}`,
    ],
    ['the token without an extension', `${origin}/${stream.streamId}`],
  ] as const) {
    const outcome = await blocked(target)
    assert.match(outcome, /^blocked/, `${what}: ${outcome}`)
  }
  assert.equal(hits, 0, 'the other listener was never asked')
  assert.equal(await status(stream.url), 200, 'its own address still works')
  ctx.step('the frame reaches nothing but its own streams')

  const closed = await probeRequest(
    page,
    probe,
    'extension_filesystem_close_stream',
    { streamId: stream.streamId },
  )
  assert.equal(closed.error, undefined)
  assert.equal(await status(stream.url), 404)
  const again = await probeRequest(
    page,
    probe,
    'extension_filesystem_close_stream',
    { streamId: stream.streamId },
  )
  assert.equal(again.error?.code, 1001)
  ctx.step('a closed stream answers 404, and closing it again is not found')

  const film = await open(files.path('film.mp4'))
  assert.equal(film.mimeType, 'video/mp4')
  const played = await inFrame<{ time: number }>(
    page,
    probe,
    `const [url] = arguments
     const until = (test) => new Promise((resolve) => {
       const timer = setInterval(() => { if (test()) { clearInterval(timer); resolve() } }, 50)
     })
     return (async () => {
       const video = document.createElement('video')
       video.muted = true
       video.src = url
       document.body.append(video)
       await video.play()
       await until(() => video.currentTime > 0.3)
       video.currentTime = 6
       await until(() => !video.seeking && video.currentTime >= 6 && video.readyState >= 2)
       const time = video.currentTime
       video.remove()
       return { time }
     })()`,
    [film.url],
  )
  assert.ok(played.time >= 6, `the video seeked to ${played.time}`)
  ctx.step('a video element plays the stream and seeks in it')

  // The address of a frame that reloads is useless to its new page (the new page asks again).
  const reloadMarker = randomUUID()
  await inFrame(
    page,
    probe,
    `const [marker] = arguments
     window.__streamReloadMarker = marker
     setTimeout(() => location.reload(), 0)`,
    [reloadMarker],
  )
  await ctx.waitFor(
    'the probe document to reload',
    () =>
      inFrame<boolean>(
        page,
        probe,
        `const [marker] = arguments
         return document.documentElement.dataset.probeReady === '1' &&
           window.__streamReloadMarker !== marker`,
        [reloadMarker],
      ).catch(() => false),
    { timeoutMs: 20_000 },
  )
  await ctx.waitFor(
    'the reloaded frame stream to be released',
    async () => (await status(film.url)) === 404,
    { timeoutMs: 10_000 },
  )
  ctx.step('a reloaded frame ends its streams')

  // SC-006: what an emulator extension does with a disk image, 100 MB in parts of 8 MiB.
  const big = content(100 * 1024 * 1024)
  files.write('big.bin', big)
  const stored = await open(files.path('big.bin'))
  assert.equal(stored.size, big.length)
  const digest = await inFrame<string>(
    page,
    probe,
    `const [url, size] = arguments
     return (async () => {
       const part = 8 * 1024 * 1024
       const all = new Uint8Array(size)
       for (let offset = 0; offset < size; offset += part) {
         const end = Math.min(offset + part, size) - 1
         const response = await fetch(url, { headers: { Range: 'bytes=' + offset + '-' + end } })
         if (response.status !== 206) throw new Error('status ' + response.status)
         all.set(new Uint8Array(await response.arrayBuffer()), offset)
       }
       const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', all))
       return Array.from(hash).map((b) => b.toString(16).padStart(2, '0')).join('')
     })()`,
    [stored.url, stored.size],
  )
  assert.equal(digest, sha256(big))
  ctx.step('a 100 MB file loaded in parts into one buffer has its own hash')
})
