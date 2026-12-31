// Shared pieces of the scenes for extension backends (spec 110, T057): the test extension
// `backend-test`, the call that runs into its wall clock, and answering its permission questions.
import { unwrap, type FlowInstance } from './flows.ts'
import type { Page } from './page.ts'
import {
  fixture,
  frameOf,
  inFrame,
  install,
  type BridgeAnswer,
  type InstalledExtension,
} from './extensions.ts'

type Instance = Page & FlowInstance

/**
 * The wall clock these scenes give a backend call: the user's own limit of this device (spec 129),
 * well under the default, so that running into it takes seconds and not the default's minute.
 */
export const WALL_CLOCK_MS = 10_000

/** Limits the calls of `extension` to {@link WALL_CLOCK_MS} on this device. */
export async function limitWallClock(
  page: Instance,
  extension: InstalledExtension,
) {
  unwrap(
    'extension_backend_limits_set',
    await page.invoke('extension_backend_limits_set', {
      extensionId: extension.id,
      values: { wallClockMs: WALL_CLOCK_MS },
    }),
  )
}

/** Installs `backend-test` with the limit of {@link limitWallClock}. */
export async function installBackend(
  page: Instance,
): Promise<InstalledExtension> {
  const backend = await install(page, fixture('e2e', 'backend-test'))
  await limitWallClock(page, backend)
  return backend
}

export const classOf = (answer: BridgeAnswer): unknown =>
  (answer.error?.details as { class?: string } | undefined)?.class

/** Waits until the page in the frame of `extension` can send requests. */
export async function ready(page: Instance, extension: InstalledExtension) {
  await page.waitForDisplayed(frameOf(extension.id), 20_000)
  const until = Date.now() + 20_000
  while (Date.now() < until) {
    const done = await inFrame<boolean>(
      page,
      extension,
      `return document.documentElement.dataset.probeReady === '1'`,
    ).catch(() => false)
    if (done) return
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
  throw new Error(`${extension.title} was not ready`)
}

/** Repeats `request` after every answer of the permission question, as the SDK's client does. */
export async function untilAllowed(
  page: Instance,
  request: () => Promise<BridgeAnswer>,
): Promise<BridgeAnswer> {
  const seen: string[] = []
  for (let asked = 0; asked < 6; asked++) {
    const answer = await request()
    if (answer.error?.code !== 1004) return answer
    seen.push(JSON.stringify(answer.error?.details))
    await page.waitForDisplayed('extension-permission-request', 10_000)
    // One request may need two permissions (the folder, then the shell), asked one per repeat. An
    // answer for once is used up by the next repeat, which then asks again: remember it.
    await page.click(
      '[data-testid="extension-permission-request"] [role="checkbox"]',
    )
    await page.click('extension-permission-allow')
  }
  throw new Error(`the permission was asked for six times: ${seen.join(' | ')}`)
}

/**
 * How many calls of `extension` ended in each class, from its log. The frame that asked is gone
 * once the extension is disabled or updated, so its answer cannot be read there.
 */
export async function endedCalls(
  page: Instance,
  extension: InstalledExtension,
) {
  const entries = unwrap<{ metadata?: string }[]>(
    'extension_logs_read',
    await page.invoke('extension_logs_read', {
      extensionId: extension.id,
      level: null,
      limit: 100,
      before: null,
    }),
  )
  const classes = entries.map(
    (entry) => (JSON.parse(entry.metadata ?? '{}') as { class?: string }).class,
  )
  return {
    cancelled: classes.filter((c) => c === 'cancelled').length,
    timeout: classes.filter((c) => c === 'timeout').length,
  }
}

/**
 * Starts the call that waits on the host until the wall clock ends it, without waiting for it.
 * Answers when the frame sent it, the start of the host's wall clock.
 */
export async function startCall(page: Instance, extension: InstalledExtension) {
  return inFrame<number>(
    page,
    extension,
    `window.callEnded = 0
     window.callStarted = Date.now()
     window.probe
       .request('extension_backend_call', { operation: 'wait', payload: null })
       .then((a) => { window.callAnswer = JSON.parse(JSON.stringify(a)); window.callEnded = Date.now() })
     return window.callStarted`,
  )
}
