import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import { createAndUnlock, unwrap, waitForWorkspace } from '../lib/flows.ts'
import {
  fixture,
  install,
  openFromLauncher,
  probeRequest,
} from '../lib/extensions.ts'
import {
  listed,
  lock,
  openMessages,
  toastsOf,
  waitForToastsGone,
  WARNING_TOAST,
  type Instance,
  type Listed,
} from '../lib/message-history.ts'

const VAULT = 'e2e-message-history-clear'
/** A line of the diagnostic log (origin `ui`) from before the clearing. */
const BEFORE = 'e2e-message-history-clear: a line from before'
const EXTENSION_ENTRY = 'e2e-message-history-clear: the probe wrote this'

/** Shows the warning toast of the speech model and returns its text. */
async function showWarning(
  ctx: ScenarioContext,
  instance: Instance,
): Promise<string> {
  unwrap(
    'emit',
    await instance.invoke('plugin:event|emit', {
      event: 'tts-speech-model-fallback',
      payload: { reason: 'memory' },
    }),
  )
  return ctx.waitFor(
    'the warning toast of the speech model',
    async () => (await toastsOf(instance, WARNING_TOAST))[0],
  )
}

/** Waits until the list passes `check`, naming what it saw when it does not. */
async function waitForList(
  ctx: ScenarioContext,
  instance: Instance,
  what: string,
  check: (entries: Listed[]) => boolean,
): Promise<void> {
  let last: Listed[] = []
  try {
    await ctx.waitFor(what, async () => {
      last = await listed(instance)
      return check(last)
    })
  } catch (error) {
    throw new Error(
      `${String(error)}\nlisted ${JSON.stringify(last, null, 2)}`,
      { cause: error },
    )
  }
  ctx.step(what, JSON.stringify(last))
}

const holds = (entries: Listed[], text: string, source: string) =>
  entries.some((entry) => entry.source === source && entry.text.includes(text))

/** After the clearing: no toast and no log line from before; the extension entry stays. */
function cleared(warning: string) {
  return (entries: Listed[]) =>
    holds(entries, EXTENSION_ENTRY, 'extension') &&
    !holds(entries, warning, 'toast') &&
    !holds(entries, BEFORE, 'log')
}

// Spec 117 US5, quickstart M8, SC-007: "Verlauf leeren" deletes the kept toasts and the diagnostic
// log of this device through spec 112's deletion; the extension logs stay. Nothing from before
// comes back after a restart, and a new toast is listed again.
scenario(
  'message-history-clear',
  { needs: { closeBehavior: 'exit' } },
  async (ctx) => {
    const { passphrase } = ctx.credentials()
    const first = await ctx.startInstance()
    await createAndUnlock(first, { name: VAULT, passphrase })

    await first.exec('console.warn(arguments[0])', [BEFORE])
    const warning = (await showWarning(ctx, first)).trim()
    const probe = await install(first, fixture('e2e', 'probe'))
    await openFromLauncher(first, probe)
    await ctx.waitFor('the probe to write its log', async () => {
      const logged = await probeRequest(
        first,
        probe,
        'extension_logging_write',
        { level: 'error', message: EXTENSION_ENTRY },
      ).catch(() => null)
      return logged !== null && logged.error === undefined
    })
    await waitForToastsGone(ctx, first)

    await openMessages(first)
    await waitForList(
      ctx,
      first,
      'the toast, the log line and the extension entry listed',
      (entries) =>
        holds(entries, warning, 'toast') &&
        holds(entries, BEFORE, 'log') &&
        holds(entries, EXTENSION_ENTRY, 'extension'),
    )

    await first.click('message-history-clear')
    await first.click('message-history-clear-confirm')
    await waitForList(
      ctx,
      first,
      'only the extension entry is left after the clearing',
      cleared(warning),
    )

    await lock(first)
    const second = await ctx.startInstance({ reusesRoot: first.root })
    unwrap(
      'open_instance',
      await second.invoke('open_instance', {
        args: { name: VAULT, passphrase },
      }),
    )
    await second.navigate(
      `tauri://localhost/workspace/${encodeURIComponent(VAULT)}`,
    )
    await waitForWorkspace(second)
    await openMessages(second)
    await waitForList(
      ctx,
      second,
      'nothing from before the clearing after a restart',
      cleared(warning),
    )

    await showWarning(ctx, second)
    await waitForList(
      ctx,
      second,
      'a new toast is listed again',
      (entries) =>
        holds(entries, warning, 'toast') &&
        holds(entries, EXTENSION_ENTRY, 'extension'),
    )
  },
)
