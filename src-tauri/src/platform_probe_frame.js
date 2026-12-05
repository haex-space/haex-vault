// The script of the platform probe's frame (spec 109, T004; `src/lib/platformProbeFrame.ts`). The
// probe's server serves it inline in the page `/__frame` (`platform_probe.rs`), and the window loads
// that page into an iframe sandboxed like an extension's: its own document, no policy of the window,
// and an opaque origin. It reads the video to test and a nonce from the query of its address and
// posts its reports to the page, which no policy of the frame can block.
;(async () => {
  const query = new URLSearchParams(location.search)
  const url = query.get('video')
  const nonce = query.get('nonce')
  const steps = []
  // The first sign of life: tells the page the script ran, whatever happens to its parts.
  parent.postMessage({ haexProbeFrame: 'started', nonce }, '*')
  // Every part has its own limit: a `play()` or `fetch` that never settles must not swallow the
  // report, or the page learns only "no report" and not which part stalled.
  const PART_LIMIT_MS = 4000
  const run = async (name, check) => {
    let timer
    const limit = new Promise((_, reject) => {
      timer = setTimeout(
        () => reject(new Error(`no answer within ${PART_LIMIT_MS} ms`)),
        PART_LIMIT_MS,
      )
    })
    try {
      steps.push({
        name,
        ok: true,
        detail: await Promise.race([check(), limit]),
      })
    } catch (error) {
      steps.push({ name, ok: false, detail: String(error) })
    } finally {
      clearTimeout(timer)
    }
  }
  const until = (element, test) =>
    new Promise((resolve, reject) => {
      const deadline = Date.now() + 4000
      const check = () => {
        if (element.error) {
          reject(new Error(`media error ${element.error.code}`))
        } else if (test()) {
          resolve()
        } else if (Date.now() > deadline) {
          reject(new Error('timed out'))
        } else {
          setTimeout(check, 50)
        }
      }
      check()
    })

  await run('range-fetch', async () => {
    const response = await fetch(url, { headers: { Range: 'bytes=1000-1999' } })
    const length = (await response.arrayBuffer()).byteLength
    const range = response.headers.get('Content-Range')
    const interval = range?.match(/^bytes (\d+)-(\d+)\/(?:\d+|\*)$/)
    if (
      response.status !== 206 ||
      length !== 1000 ||
      interval?.[1] !== '1000' ||
      interval?.[2] !== '1999'
    ) {
      throw new Error(`status ${response.status}, ${length} bytes, ${range}`)
    }
    return range
  })

  let video
  await run('video-play', async () => {
    video = document.createElement('video')
    video.muted = true
    video.preload = 'metadata'
    video.src = url
    document.body.append(video)
    await video.play()
    await until(video, () => video.currentTime > 0.3)
    return `currentTime ${video.currentTime.toFixed(2)}`
  })

  await run('video-seek', async () => {
    if (!video) throw new Error('the video did not play')
    video.currentTime = 6
    await until(
      video,
      () => !video.seeking && video.currentTime >= 6 && video.readyState >= 2,
    )
    return `currentTime ${video.currentTime.toFixed(2)}`
  })

  parent.postMessage({ haexProbeFrame: true, nonce, steps }, '*')
})()
