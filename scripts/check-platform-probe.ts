import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { Script } from 'node:vm'

import { runPlatformProbe } from '../src/lib/platformProbe.ts'
import {
  FRAME_STEP,
  frameProbeDocument,
  frameSilenceDetail,
  judgeFrameReport,
} from '../src/lib/platformProbeFrame.ts'
import { judgeProbe } from './lib/platformProbeResult.ts'

const answering = (status: number, body: string): typeof fetch =>
  (async () => new Response(body, { status })) as typeof fetch

test('a healthy loopback passes both steps', async () => {
  const report = await runPlatformProbe(4000, answering(200, 'ok'), 'UA')
  assert.deepEqual(report, {
    steps: [
      { name: 'webview', ok: true },
      { name: 'loopback-fetch', ok: true, detail: undefined },
    ],
    userAgent: 'UA',
  })
})

test('the probe fetches its own port on 127.0.0.1', async () => {
  let asked = ''
  const recording = (async (url: string | URL | Request) => {
    asked = String(url)
    return new Response('ok')
  }) as typeof fetch
  await runPlatformProbe(41873, recording, 'UA')
  assert.equal(asked, 'http://127.0.0.1:41873/__probe')
})

test('a blocked fetch fails the step with its reason', async () => {
  const blocked = (async () => {
    throw new TypeError('Failed to fetch')
  }) as typeof fetch
  const report = await runPlatformProbe(4000, blocked, 'UA')
  assert.deepEqual(report.steps[1], {
    name: 'loopback-fetch',
    ok: false,
    detail: 'TypeError: Failed to fetch',
  })
})

test('the context and policy violations explain a blocked fetch', async () => {
  const blocked = (async () => {
    throw new TypeError('Failed to fetch')
  }) as typeof fetch
  const report = await runPlatformProbe(4000, blocked, 'UA', {
    origin: 'http://tauri.localhost',
    secure: false,
    violations: () => ['connect-src http://127.0.0.1:4000/__probe'],
  })
  assert.deepEqual(report.steps[1], {
    name: 'context',
    ok: true,
    detail: 'origin http://tauri.localhost, secure context false',
  })
  assert.equal(
    report.steps[2]?.detail,
    'TypeError: Failed to fetch; policy violations: connect-src http://127.0.0.1:4000/__probe',
  )
})

test('a wrong answer fails the step', async () => {
  const report = await runPlatformProbe(4000, answering(404, ''), 'UA')
  assert.equal(report.steps[1]?.ok, false)
  assert.equal(report.steps[1]?.detail, 'status 404, body ""')
})

test('the CI judges the last result line', () => {
  const output = [
    'some log',
    'HAEX_PROBE_RESULT {"ok":false}',
    '[INFO] HAEX_PROBE_RESULT {"ok":true,"steps":[]}',
  ].join('\n')
  assert.deepEqual(judgeProbe(output, 0), {
    ok: true,
    message: 'platform probe passed',
  })
})

test('the CI fails without a result line, on ok false and on a non-zero exit', () => {
  assert.equal(judgeProbe('nothing here', 0).ok, false)
  assert.equal(judgeProbe('HAEX_PROBE_RESULT {"ok":false}', 1).ok, false)
  assert.equal(judgeProbe('HAEX_PROBE_RESULT {"ok":true}', 2).ok, false)
  assert.equal(judgeProbe('HAEX_PROBE_RESULT not json', 0).ok, false)
})

test('logcat lines without an exit code can pass', () => {
  assert.equal(
    judgeProbe('10-08 I HaexVault: HAEX_PROBE_RESULT {"ok":true}', null).ok,
    true,
  )
})

// Spec 109 (T003): a sandboxed frame, as an extension's is, must reach the media server.

const FRAME_SCRIPT = new URL(
  '../public/platform-probe-frame.js',
  import.meta.url,
)

test('the frame step has its own name', () => {
  assert.equal(FRAME_STEP, 'extension-frame-stream')
})

test('the frame document loads its script from the app and names the video', () => {
  const html = frameProbeDocument(
    'http://tauri.localhost/platform-probe-frame.js',
    'http://127.0.0.1:41873/abc',
  )
  assert.match(
    html,
    /<script src="http:\/\/tauri\.localhost\/platform-probe-frame\.js"><\/script>/,
  )
  assert.match(html, /data-video="http:\/\/127\.0\.0\.1:41873\/abc"/)
})

test('the frame document escapes what it is given', () => {
  const html = frameProbeDocument('x"><b>', 'a"&b')
  assert.doesNotMatch(html, /<b>/)
  assert.match(html, /data-video="a&quot;&amp;b"/)
})

test('the frame document carries the nonce the frame echoes', () => {
  const html = frameProbeDocument('x.js', 'v', 'n"1')
  assert.match(html, /data-nonce="n&quot;1"/)
})

test('a silent frame says how far it got', () => {
  const detail = frameSilenceDetail(
    16000,
    { loaded: true, started: false, fromFrame: 0, fromWindow: 0 },
    ['script-src http://tauri.localhost/x.js'],
  )
  assert.match(detail, /no report within 16000 ms/)
  assert.match(detail, /frame loaded: yes/)
  assert.match(detail, /script started: no/)
  assert.match(detail, /policy violations: script-src/)
})

test('a frame report with every part passing passes the step', () => {
  const step = judgeFrameReport({
    haexProbeFrame: true,
    steps: [
      { name: 'range-fetch', ok: true, detail: 'bytes 1000-1999/9000' },
      { name: 'video-play', ok: true },
      { name: 'video-seek', ok: true },
    ],
  })
  assert.equal(step.name, FRAME_STEP)
  assert.equal(step.ok, true)
})

test('a part that failed fails the step and names itself', () => {
  const step = judgeFrameReport({
    haexProbeFrame: true,
    steps: [
      { name: 'range-fetch', ok: false, detail: 'TypeError: Failed to fetch' },
      { name: 'video-play', ok: true },
    ],
  })
  assert.equal(step.ok, false)
  assert.match(step.detail ?? '', /range-fetch: TypeError: Failed to fetch/)
})

test('no report, or one that is not a list of parts, fails the step', () => {
  assert.equal(judgeFrameReport(undefined).ok, false)
  assert.equal(judgeFrameReport({ haexProbeFrame: true }).ok, false)
  assert.equal(judgeFrameReport({ haexProbeFrame: true, steps: [] }).ok, false)
  assert.equal(judgeFrameReport('ok').ok, false)
})

test('the CI fails when the frame step failed', () => {
  const line =
    'HAEX_PROBE_RESULT {"ok":false,"steps":[{"name":"extension-frame-stream","ok":false}]}'
  assert.equal(judgeProbe(line, 1).ok, false)
})

test('the frame script is valid JavaScript', () => {
  assert.doesNotThrow(
    () => new Script(readFileSync(FRAME_SCRIPT, 'utf8'), { filename: 'frame' }),
  )
})
