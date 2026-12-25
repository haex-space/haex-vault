// The file stream suite of the test extension (spec 111 T048): the order of its checks, what each
// writes, and how a check that did not pass, a refused or missing file and the deadline show.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { runSuite } from './suite.js'

const EXT = '0b6c1c2e-9a51-5d8e-8f3a-2a4c5e6f7a8b'
const SIZE = 1024 * 1024
const ORIGIN = 'http://127.0.0.1:4000'
const FILES = {
  data: '/tmp/haex-selftest-r/data.bin',
  film: '/tmp/haex-selftest-r/film.mp4',
}

/** The bytes `from..=to` of the data file: byte `i` is `i % 251`. */
const pattern = (from, to) =>
  Uint8Array.from({ length: to - from + 1 }, (_, k) => (from + k) % 251)

/** A frame in which every stream works, unless `change` says otherwise. */
function frame(change = {}) {
  let clock = 0
  const closed = new Set()
  const calls = []
  const env = {
    now: () => clock,
    sleep: async (ms) => {
      clock += ms
    },
    request: async (method, params) => {
      calls.push([method, params])
      if (change.request) {
        const answer = await change.request(method, params, calls)
        if (answer !== undefined) return answer
      }
      if (method === 'extension_filesystem_open_stream') {
        const film = params.path === FILES.film
        const id = film ? 'tok-film' : 'tok-data'
        return {
          streamId: id,
          url: `${ORIGIN}/${EXT}/${id}`,
          size: film ? 88_593 : SIZE,
          mimeType: film ? 'video/mp4' : 'application/octet-stream',
        }
      }
      if (method === 'extension_filesystem_close_stream') {
        if (closed.has(params.streamId))
          throw { code: 1001, message: 'not found' }
        closed.add(params.streamId)
        return null
      }
      throw { code: 9999, message: `unexpected ${method}` }
    },
    fetch: async (url, init = {}) => {
      if (change.fetch) {
        const answer = await change.fetch(url, init)
        if (answer !== undefined) return answer
      }
      const own = url.startsWith(`${ORIGIN}/${EXT}/`)
      if (!own) throw new TypeError('blocked by the policy')
      if (closed.has(url.split('/').pop()))
        return { status: 404, arrayBuffer: async () => new ArrayBuffer(0) }
      const range = init.headers?.Range
      if (!range)
        return { status: 200, arrayBuffer: async () => new ArrayBuffer(0) }
      const [from, to] = range.replace('bytes=', '').split('-').map(Number)
      return { status: 206, arrayBuffer: async () => pattern(from, to).buffer }
    },
    playVideo: async () => change.video ?? { played: true, seeked: true },
  }
  return { env, calls }
}

async function run(env, options = {}) {
  const rows = []
  const count = await runSuite({
    env,
    suite: 'files',
    files: options.files === undefined ? FILES : options.files,
    deadline: options.deadline ?? 60_000,
    firstSeq: options.firstSeq,
    write: async (row) => {
      rows.push(row)
    },
  })
  return { rows, count }
}

const outcomes = (rows) => rows.map((r) => [r.checkId, r.outcome])

test('every check runs in order, passes in a working frame and is written as it ends', async () => {
  const { rows, count } = await run(frame().env)
  assert.deepEqual(outcomes(rows), [
    ['files.open', 'passed'],
    ['files.range-last', 'passed'],
    ['files.range-first', 'passed'],
    ['files.policy', 'passed'],
    ['files.close', 'passed'],
    ['files.video', 'passed'],
  ])
  assert.deepEqual(
    rows.map((r) => r.seq),
    [1, 2, 3, 4, 5, 6],
  )
  assert.equal(count, 6)
  assert.ok(
    rows.every((r) => r.suite === 'files' && r.name && r.durationMs >= 0),
  )
})

test('the rows are numbered from the first seq the suite is given', async () => {
  const { rows, count } = await run(frame().env, { firstSeq: 1001 })
  assert.deepEqual(
    rows.map((r) => r.seq),
    [1001, 1002, 1003, 1004, 1005, 1006],
  )
  assert.equal(count, 6)
})

test('a first open that asks the person waits for the answer and goes on', async () => {
  let asked = 0
  const { env } = frame({
    request: (method) => {
      if (method === 'extension_filesystem_open_stream' && asked < 2) {
        asked += 1
        throw { code: 1004, message: 'ask the user' }
      }
    },
  })
  const { rows } = await run(env)
  assert.equal(rows[0].outcome, 'passed')
  assert.equal(asked, 2)
})

test('a refused open fails with the reason and skips what needs the stream; the video still runs', async () => {
  const { env } = frame({
    request: (method, params) => {
      if (
        method === 'extension_filesystem_open_stream' &&
        params.path === FILES.data
      ) {
        throw { code: 1002, message: 'denied' }
      }
    },
  })
  const { rows } = await run(env)
  assert.deepEqual(outcomes(rows), [
    ['files.open', 'failed'],
    ['files.range-last', 'skipped'],
    ['files.range-first', 'skipped'],
    ['files.policy', 'skipped'],
    ['files.close', 'skipped'],
    ['files.video', 'passed'],
  ])
  assert.match(rows[0].detail, /1002.*denied/)
  assert.equal(rows[1].detail, 'files.open did not pass')
})

test('a device without free paths is not applicable, not failed', async () => {
  const { env } = frame({
    request: (method) => {
      if (method === 'extension_filesystem_open_stream')
        throw { code: 8001, message: 'no free paths' }
    },
  })
  const { rows } = await run(env)
  assert.equal(rows[0].outcome, 'not_applicable')
  assert.equal(rows[5].outcome, 'not_applicable')
  assert.equal(rows[1].outcome, 'skipped')
})

test('a range read in the wrong place fails and says where', async () => {
  const { env } = frame({
    fetch: (url, init) => {
      if (init.headers?.Range === 'bytes=0-4095') {
        return { status: 206, arrayBuffer: async () => pattern(1, 4096).buffer }
      }
    },
  })
  const { rows } = await run(env)
  const first = rows.find((r) => r.checkId === 'files.range-first')
  assert.equal(first.outcome, 'failed')
  assert.match(first.detail, /byte 0/)
})

test('an address the policy should block but lets through fails the policy check', async () => {
  const { env } = frame({
    fetch: (url) => {
      if (!url.includes(`/${EXT}/`))
        return { status: 200, arrayBuffer: async () => new ArrayBuffer(0) }
    },
  })
  const { rows } = await run(env)
  assert.equal(rows.find((r) => r.checkId === 'files.policy').outcome, 'failed')
})

test('a video that does not play fails with what it saw', async () => {
  const { env } = frame({
    video: { played: false, seeked: false, detail: 'error 4' },
  })
  const { rows } = await run(env)
  const video = rows.find((r) => r.checkId === 'files.video')
  assert.equal(video.outcome, 'failed')
  assert.match(video.detail, /error 4/)
})

test('checks after the deadline are skipped with the reason', async () => {
  const { env } = frame({
    request: async (method, params, calls) => {
      if (calls.length === 1) await env.sleep(70_000)
    },
  })
  const { rows } = await run(env, { deadline: 60_000 })
  assert.equal(rows[0].outcome, 'passed')
  assert.ok(
    rows
      .slice(1)
      .every((r) => r.outcome === 'skipped' && /deadline/.test(r.detail)),
  )
})

test('without test files every check is not applicable', async () => {
  const { rows } = await run(frame().env, { files: {} })
  assert.equal(rows.length, 6)
  assert.ok(rows.every((r) => r.outcome === 'not_applicable'))
})

test('an unknown suite delivers nothing', async () => {
  const rows = []
  const count = await runSuite({
    env: frame().env,
    suite: 'nope',
    files: FILES,
    deadline: 60_000,
    write: async (row) => rows.push(row),
  })
  assert.equal(count, 0)
  assert.equal(rows.length, 0)
})

const closedStreams = (calls) =>
  calls
    .filter(([method]) => method === 'extension_filesystem_close_stream')
    .map(([, params]) => params.streamId)

test('a data stream that fails its checks is closed all the same', async () => {
  const { env, calls } = frame({
    request: (method, params) => {
      if (
        method === 'extension_filesystem_open_stream' &&
        params.path === FILES.data
      ) {
        return {
          streamId: 'tok-data',
          url: `${ORIGIN}/${EXT}/tok-data`,
          size: 1,
          mimeType: 'application/octet-stream',
        }
      }
    },
  })
  const { rows } = await run(env)
  assert.equal(rows[0].outcome, 'failed')
  assert.deepEqual(closedStreams(calls), ['tok-data', 'tok-film'])
})

test('the data stream is closed when the deadline skips the close check', async () => {
  const { env, calls } = frame({
    request: async (method, params, made) => {
      if (made.length === 1) await env.sleep(70_000)
    },
  })
  await run(env, { deadline: 60_000 })
  assert.deepEqual(closedStreams(calls), ['tok-data'])
})

test('a result that cannot be written still closes the data stream', async () => {
  const { env, calls } = frame()
  await assert.rejects(
    runSuite({
      env,
      suite: 'files',
      files: FILES,
      deadline: 60_000,
      write: async () => {
        throw new Error('the table is gone')
      },
    }),
    /the table is gone/,
  )
  assert.deepEqual(closedStreams(calls), ['tok-data'])
})
