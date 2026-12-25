// The test extension of the device self-test (spec 111 T047, contracts/test-extension.md): serves
// the tool `selftest_run` through the released vault-sdk and writes each result of a suite into its
// own table `selftest_results_no_sync`, which HaexVault reads after the call. `build.sh` bundles
// this file with `suite.js` and the SDK into app.js.
import { createHaexVaultSdk } from '@haex-space/vault-sdk'
import manifest from './manifest.json'
import { runSuite } from './suite.js'

const sdk = createHaexVaultSdk({ manifest })
/** Time kept back from the deadline, so the last result is written before HaexVault stops waiting. */
const MARGIN_MS = 2_000
/**
 * `seq` is unique across all suites of a run: each suite numbers from its own block, by its place
 * in the manifest. A suite writes far fewer rows than a block holds (HaexVault keeps 500 per run).
 */
const SEQ_BLOCK = 1_000

function log(text) {
  const item = document.createElement('li')
  item.textContent = `${new Date().toLocaleTimeString()} ${text}`
  document.getElementById('log').prepend(item)
  console.info('[selftest]', text)
}

/** Plays `url` muted, seeks to the middle once it plays, and says what happened within 10 s. */
function playVideo(url) {
  return new Promise((resolve) => {
    const video = document.createElement('video')
    video.muted = true
    video.playsInline = true
    let played = false
    let timer
    const done = (seeked, detail) => {
      clearTimeout(timer)
      video.remove()
      resolve({ played, seeked, detail })
    }
    timer = setTimeout(
      () =>
        done(
          false,
          played
            ? 'the seek did not end within 10 s'
            : 'it did not start within 10 s',
        ),
      10_000,
    )
    video.addEventListener('error', () =>
      done(false, `media error ${video.error?.code ?? '?'}`),
    )
    video.addEventListener('timeupdate', () => {
      if (!played && video.currentTime > 0) {
        played = true
        video.currentTime = video.duration / 2
      }
    })
    video.addEventListener('seeked', () => {
      if (played) done(true)
    })
    video.src = url
    // Above the log: WebKitGTK does not play a muted video outside the visible part of the page.
    document.body.prepend(video)
    video.play().catch((error) => done(false, `play was refused: ${error}`))
  })
}

const env = {
  request: (method, params) => sdk.request(method, params),
  fetch: (url, init) => fetch(url, init),
  playVideo,
  now: () => Date.now(),
  sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
}

sdk.tools.register('selftest_run', async (input) => {
  await sdk.ready()
  const table = sdk.getTableName('selftest_results_no_sync')
  const runId = String(input.runId)
  const suite = String(input.suite)
  const deadline =
    Date.now() + Math.max(0, Number(input.deadlineMs) - MARGIN_MS)
  const place = manifest.selftest.suites.findIndex(({ id }) => id === suite)
  log(`suite ${suite} of run ${runId} started`)
  const count = await runSuite({
    env,
    suite,
    files: input.files ?? {},
    deadline,
    firstSeq: Math.max(0, place) * SEQ_BLOCK + 1,
    write: (row) =>
      sdk.database.insert(table, {
        run_id: runId,
        seq: row.seq,
        suite: row.suite,
        check_id: row.checkId,
        name: row.name,
        outcome: row.outcome,
        duration_ms: row.durationMs,
        detail: row.detail,
      }),
  })
  log(`suite ${suite} of run ${runId} wrote ${count} results`)
  return { done: true, count }
})
