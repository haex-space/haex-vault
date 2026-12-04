/**
 * The frame half of the platform probe (spec 109, T004, research R5). An extension runs in a
 * sandboxed iframe without `allow-same-origin`, so its origin is opaque and every request to the
 * media server is a cross-origin one. This step asks the question spec 109 stands on: may such a
 * frame read the media server with `fetch` and a `Range` header, and play and seek a video from it?
 *
 * The frame's page comes from the probe's own server (`platform_probe.rs`, route `/__frame`, script
 * `platform_probe_frame.js`) and not from the window: a page of the window would inherit the
 * window's policy, which an extension's page does not. It still does not stand in for the
 * `haex-ext` page of a real extension; the end-to-end scenario of spec 109 (T024) checks that.
 *
 * This file is the part without a DOM, so the Node checks run it; the frame itself is built by
 * `runFrameProbe` in `platformProbeMedia.ts`.
 */
import type { ProbeStep } from './platformProbe.ts'

/** The name of the step in the probe's report. */
export const FRAME_STEP = 'extension-frame-stream'

/** The route of the frame's page on the probe's server. */
export const FRAME_PATH = '/__frame'

/** One part of the frame's report, as `platform-probe-frame.js` sends it. */
interface FramePart {
  name: string
  ok: boolean
  detail?: string
}

/**
 * The address of the frame's page: the video to read and the nonce to echo travel in its query. The
 * nonce lets the window recognise the frame's messages without trusting `event.source`.
 */
export function frameProbeUrl(
  port: number,
  videoUrl: string,
  nonce: string,
): string {
  const query = new URLSearchParams({ video: videoUrl, nonce })
  return `http://127.0.0.1:${port}${FRAME_PATH}?${query}`
}

function isPart(value: unknown): value is FramePart {
  if (typeof value !== 'object' || value === null) return false
  const part = value as Record<string, unknown>
  return typeof part.name === 'string' && typeof part.ok === 'boolean'
}

/** The step the frame's message makes: passed only when every part passed. */
export function judgeFrameReport(message: unknown): ProbeStep {
  const report = message as { haexProbeFrame?: unknown; steps?: unknown }
  const parts =
    typeof message === 'object' &&
    message !== null &&
    report.haexProbeFrame === true &&
    Array.isArray(report.steps) &&
    report.steps.length > 0 &&
    report.steps.every(isPart)
      ? (report.steps as FramePart[])
      : undefined
  if (!parts) {
    return { name: FRAME_STEP, ok: false, detail: 'no usable report' }
  }
  const failed = parts.filter((part) => !part.ok)
  const detail = (failed.length ? failed : parts)
    .map((part) =>
      failed.length
        ? `${part.name}: ${part.detail ?? 'failed'}`
        : part.detail
          ? `${part.name} ${part.detail}`
          : part.name,
    )
    .join('; ')
  return { name: FRAME_STEP, ok: failed.length === 0, detail }
}

/** What the page saw of the frame while it waited: how far the frame got before it fell silent. */
export interface FrameStages {
  /** The iframe's `load` event fired. */
  loaded: boolean
  /** The frame's script ran far enough to send its first message. */
  started: boolean
  /** Messages the page received that carried the frame's nonce. */
  fromFrame: number
  /** Messages the page received that came from the frame's window. */
  fromWindow: number
}

/** The detail of the step when the frame never reported: where it stopped, and what the policy said. */
export function frameSilenceDetail(
  limitMs: number,
  stages: FrameStages,
  violations: string[],
): string {
  const seen = (flag: boolean) => (flag ? 'yes' : 'no')
  return (
    `no report within ${limitMs} ms (frame loaded: ${seen(stages.loaded)}, ` +
    `script started: ${seen(stages.started)}, messages with its nonce: ${stages.fromFrame}, ` +
    `from its window: ${stages.fromWindow})` +
    (violations.length ? `; policy violations: ${violations.join(', ')}` : '')
  )
}
