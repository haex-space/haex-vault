// The suites of the test extension (spec 111 T048, contracts/test-extension.md). The first is the
// file streams of spec 109, the checks of `scripts/e2e/scenarios/extension-file-streams.test.ts` run
// from inside the frame, so a web view other than Linux's is checked too.
//
// The checks know the frame only through `env`, so they run under `node --test` with a fake:
// `request(method, params)` is the bridge (it rejects with `{ code, message }`), `fetch` is the
// frame's, `playVideo(url)` plays and seeks a video, `now()` and `sleep(ms)` keep the time.

const OPEN = 'extension_filesystem_open_stream'
const CLOSE = 'extension_filesystem_close_stream'
/** The bridge asks the person first (`PermissionPending`). */
const ASK = 1004
/** This device has no free paths (a phone). */
const NO_FREE_PATHS = 8001
const DATA_SIZE = 1024 * 1024
const PART = 4096
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/

class Outcome extends Error {
  constructor(outcome, detail) {
    super(detail)
    this.outcome = outcome
  }
}

const fail = (detail) => {
  throw new Outcome('failed', detail)
}

/** An error of the bridge as text. */
const said = (error) =>
  error && typeof error === 'object' && 'code' in error
    ? `${error.code}: ${error.message ?? ''}`.trim()
    : String(error)

/** Opens `path` as a stream; a question to the person is waited for until `deadline`. */
async function openStream(env, path, deadline) {
  for (;;) {
    try {
      return await env.request(OPEN, { path })
    } catch (error) {
      if (error?.code === NO_FREE_PATHS) {
        throw new Outcome(
          'not_applicable',
          'this device has no free paths to stream from',
        )
      }
      if (error?.code !== ASK || env.now() >= deadline)
        fail(`the stream did not open: ${said(error)}`)
      await env.sleep(500)
    }
  }
}

/** Reads `from..=to` of the data file and checks that byte `i` is `i % 251`. */
async function readPart(env, url, from, to) {
  const answer = await env.fetch(url, {
    headers: { Range: `bytes=${from}-${to}` },
  })
  if (answer.status !== 206)
    fail(`the range ${from}-${to} answered ${answer.status}, not 206`)
  const bytes = new Uint8Array(await answer.arrayBuffer())
  if (bytes.length !== to - from + 1)
    fail(`the range ${from}-${to} gave ${bytes.length} bytes`)
  const wrong = bytes.findIndex((b, k) => b !== (from + k) % 251)
  if (wrong >= 0)
    fail(`byte ${wrong} of the range ${from}-${to} is ${bytes[wrong]}`)
}

/** Whether the frame's policy refuses `url`. */
async function blocked(env, url) {
  try {
    await env.fetch(url)
    return false
  } catch {
    return true
  }
}

/** The checks of the file stream suite, in order; `needs` names a check that has to pass first. */
function fileChecks(files) {
  const state = {}
  return [
    {
      id: 'files.open',
      name: 'Open the data file as a stream',
      run: async (env, deadline) => {
        const stream = await openStream(env, files.data, deadline)
        if (stream.size !== DATA_SIZE)
          fail(`the stream has ${stream.size} bytes, not ${DATA_SIZE}`)
        if (stream.mimeType !== 'application/octet-stream')
          fail(`the type is ${stream.mimeType}`)
        const parts = new URL(stream.url).pathname.split('/').filter(Boolean)
        if (
          parts.length !== 2 ||
          !UUID.test(parts[0]) ||
          parts[1] !== stream.streamId
        ) {
          fail(`the address is not <extension id>/<stream id>: ${stream.url}`)
        }
        state.stream = stream
      },
    },
    {
      id: 'files.range-last',
      name: 'Read the last 4 KiB through the address',
      needs: 'files.open',
      run: (env) =>
        readPart(env, state.stream.url, DATA_SIZE - PART, DATA_SIZE - 1),
    },
    {
      id: 'files.range-first',
      name: 'Read the first 4 KiB through the address',
      needs: 'files.open',
      run: (env) => readPart(env, state.stream.url, 0, PART - 1),
    },
    {
      id: 'files.policy',
      name: "The frame is refused the media server outside its extension's path",
      needs: 'files.open',
      run: async (env) => {
        const { url, streamId } = state.stream
        const origin = new URL(url).origin
        const elsewhere = [
          [
            'the token under another extension',
            `${origin}/${crypto.randomUUID()}/${streamId}`,
          ],
          ['the token without an extension', `${origin}/${streamId}`],
        ]
        for (const [what, target] of elsewhere) {
          if (!(await blocked(env, target))) fail(`${what} was reached`)
        }
        const own = await env.fetch(url)
        if (own.status !== 200) fail(`its own address answered ${own.status}`)
      },
    },
    {
      id: 'files.close',
      name: 'A closed stream answers 404 and closing it again is not found',
      needs: 'files.open',
      run: async (env) => {
        const { url, streamId } = state.stream
        await env.request(CLOSE, { streamId })
        const after = await env.fetch(url)
        if (after.status !== 404)
          fail(`the closed stream answered ${after.status}`)
        try {
          await env.request(CLOSE, { streamId })
        } catch (error) {
          if (error?.code === 1001) return
          fail(`closing again answered ${said(error)}`)
        }
        fail('closing again succeeded')
      },
    },
    {
      id: 'files.video',
      name: 'Play a video from a stream and seek in it',
      run: async (env, deadline) => {
        const film = await openStream(env, files.film, deadline)
        if (film.mimeType !== 'video/mp4')
          fail(`the film's type is ${film.mimeType}`)
        const seen = await env.playVideo(film.url)
        if (!seen.played)
          fail(`the video did not play: ${seen.detail ?? 'no reason'}`)
        if (!seen.seeked)
          fail(`the video did not seek: ${seen.detail ?? 'no reason'}`)
      },
    },
  ]
}

const SUITES = { files: fileChecks }

/**
 * `env` with a record of the streams it has open, so that `release` closes what a check left:
 * a failed or skipped check, or a result that could not be written, must not keep a stream.
 */
function trackStreams(env) {
  const open = new Set()
  return {
    env: {
      ...env,
      request: async (method, params) => {
        const answer = await env.request(method, params)
        if (method === OPEN) open.add(answer.streamId)
        if (method === CLOSE) open.delete(params.streamId)
        return answer
      },
    },
    release: async () => {
      for (const streamId of open) {
        // The suite's results count; a stream that does not close goes with the frame.
        await env.request(CLOSE, { streamId }).catch(() => {})
      }
    },
  }
}

/**
 * Runs `suite` and hands each result to `write` as it ends; returns how many were written. A
 * check whose `needs` did not pass is skipped, and so is every check once `deadline` (a time of
 * `env.now()`) has passed. Without the test files every check is not applicable. The rows are
 * numbered from `firstSeq`, since `seq` must be unique across all suites of a run.
 */
export async function runSuite({
  env,
  suite,
  files,
  deadline,
  write,
  firstSeq = 1,
}) {
  const checks = SUITES[suite]?.(files ?? {})
  if (!checks) return 0
  const passed = new Set()
  let seq = firstSeq - 1
  const tracked = trackStreams(env)
  try {
    for (const check of checks) {
      const started = env.now()
      let outcome = 'passed'
      let detail = null
      if (!files?.data || !files?.film) {
        outcome = 'not_applicable'
        detail = 'the app gave no test files'
      } else if (started >= deadline) {
        outcome = 'skipped'
        detail = 'the deadline of the suite passed'
      } else if (check.needs && !passed.has(check.needs)) {
        outcome = 'skipped'
        detail = `${check.needs} did not pass`
      } else {
        try {
          await check.run(tracked.env, deadline)
          passed.add(check.id)
        } catch (error) {
          outcome = error instanceof Outcome ? error.outcome : 'failed'
          detail = error instanceof Outcome ? error.message : said(error)
        }
      }
      seq += 1
      await write({
        seq,
        suite,
        checkId: check.id,
        name: check.name,
        outcome,
        durationMs: Math.max(0, Math.round(env.now() - started)),
        detail,
      })
    }
  } finally {
    await tracked.release()
  }
  return seq - firstSeq + 1
}
