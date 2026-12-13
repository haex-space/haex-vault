import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import type { ScenarioContext } from '../lib/scenario.ts'
import {
  createAndUnlock,
  openLauncher,
  unwrap,
  waitForWorkspace,
} from '../lib/flows.ts'
import { typeChecked, valueOf } from '../lib/fields.ts'
import { PROCESS_END_LIMIT_MS } from '../lib/close-promises.ts'
import {
  KEY,
  openSettings,
  runAction,
  waitForLocation,
} from '../lib/settings.ts'
import { errorToasts, successToasts } from '../lib/toasts.ts'
import {
  fixture,
  install,
  openFromLauncher,
  probeRequest,
} from '../lib/extensions.ts'

type Instance = Awaited<ReturnType<ScenarioContext['startInstance']>>

const VAULT = 'e2e-message-history'
const WARNING_TOAST = '[data-sonner-toast][data-type="warning"]'
const TOASTS_GONE_MS = 30_000
/** A real line of the diagnostic log (origin `ui`), written just before the error toast. */
const CAUSE = 'e2e-message-history: the cause of the next error'
const EXTENSION_ERROR = 'e2e-message-history: the probe failed'
/** A search no entry matches. */
const NO_MATCH = 'e2e-message-history: nowhere to be found'

interface Listed {
  kind: string
  text: string
  source?: string
  /** The name of the extension that wrote it. */
  origin?: string
}

interface Neighbour {
  source: string
  current: boolean
  text: string
}

/** Closes the vault, which ends the app (spec 013), and lets go of the driver. */
async function lock(instance: Instance): Promise<void> {
  await openLauncher(instance)
  await instance.press('lock-instance')
  await instance.waitForEnd(PROCESS_END_LIMIT_MS)
  await instance.stop()
}

function toastsOf(instance: Instance, selector: string): Promise<string[]> {
  return instance.exec<string[]>(
    `return [...document.querySelectorAll(arguments[0])].map((toast) => toast.textContent || '')`,
    [selector],
  )
}

/** The entries of "Meldungen" as listed: their kind and their text. */
function listed(instance: Instance): Promise<Listed[]> {
  return instance.exec<Listed[]>(
    `return [...document.querySelectorAll('[data-testid="message-history-entry"]')].map((entry) => ({ kind: entry.dataset.kind ?? '', source: entry.dataset.source ?? '', text: (entry.textContent ?? '').trim() }))`,
  )
}

/** The neighbours the open sheet lists. */
function neighbours(instance: Instance): Promise<Neighbour[]> {
  return instance.exec<Neighbour[]>(
    `return [...document.querySelectorAll('[data-testid="message-history-neighbour"]')].map((entry) => ({ source: entry.dataset.source ?? '', current: entry.dataset.current === 'true', text: (entry.textContent ?? '').trim() }))`,
  )
}

/** Opens the listed entry of `kind` whose text holds `text`; false when none is listed. */
function openEntry(
  instance: Instance,
  kind: string,
  text: string,
): Promise<boolean> {
  return instance.exec<boolean>(
    `const entry = [...document.querySelectorAll('[data-testid="message-history-entry"]')].find((e) => e.dataset.kind === arguments[0] && (e.textContent ?? '').includes(arguments[1])); entry?.click(); return Boolean(entry)`,
    [kind, text],
  )
}

async function openMessages(instance: Instance): Promise<void> {
  const opened = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: '/general/messages',
  })
  assert.ok(opened.ok, JSON.stringify(opened))
  await waitForLocation(instance, 'general.messages')
}

/** Ticks `value` in the filter select `hook` and closes its list. */
async function tick(instance: Instance, hook: string, value: string) {
  await instance.click(hook)
  await instance.click(`[role="menuitemcheckbox"][data-value="${value}"]`)
  await instance.typeToFocused(KEY.escape)
}

/** Waits until every listed entry passes `keep` and every text of `want` is listed. */
async function assertFiltered(
  ctx: ScenarioContext,
  instance: Instance,
  what: string,
  keep: (entry: Listed) => boolean,
  want: string[],
): Promise<void> {
  let last: Listed[] = []
  try {
    await ctx.waitFor(what, async () => {
      last = await listed(instance)
      return (
        last.length > 0 &&
        last.every(keep) &&
        want.every((text) => last.some((entry) => entry.text.includes(text)))
      )
    })
  } catch (error) {
    throw new Error(
      `${String(error)}\nwanted ${JSON.stringify(want)}\nlisted ${JSON.stringify(last, null, 2)}`,
      { cause: error },
    )
  }
  ctx.step(what, JSON.stringify(last))
}

/** Each filter narrows the list, a search that matches nothing offers the reset, the filters stay
 * when the page is left, and the reset brings the full list back (quickstart M3). */
async function assertFilters(
  ctx: ScenarioContext,
  instance: Instance,
  expected: Listed[],
  absent: string,
): Promise<void> {
  await tick(instance, 'message-history-kinds', 'error')
  await assertFiltered(
    ctx,
    instance,
    'only errors listed',
    (entry) => entry.kind === 'error',
    [EXTENSION_ERROR],
  )
  await tick(instance, 'message-history-sources', 'extension')
  await assertFiltered(
    ctx,
    instance,
    'only extension errors listed',
    (entry) => entry.kind === 'error' && entry.source === 'extension',
    [EXTENSION_ERROR],
  )
  await tick(instance, 'message-history-kinds', '')
  await tick(instance, 'message-history-sources', '')
  await typeChecked(instance, 'message-history-search', CAUSE.toUpperCase())
  await assertFiltered(
    ctx,
    instance,
    'the search finds the log line without regard to case',
    (entry) => entry.text.includes(CAUSE),
    [CAUSE],
  )
  await typeChecked(instance, 'message-history-search', NO_MATCH)
  await instance.waitForDisplayed('message-history-reset')
  ctx.step('a search without a match offers the reset')

  const left = await runAction(instance, 'wm.app.open', {
    appId: 'system.settings',
    at: '/general/basic',
  })
  assert.ok(left.ok, JSON.stringify(left))
  await waitForLocation(instance, 'general.basic')
  await openMessages(instance)
  assert.equal(await valueOf(instance, 'message-history-search'), NO_MATCH)
  await instance.waitForDisplayed('message-history-reset')
  ctx.step('the filters stay when the page is left')

  await instance.click('message-history-reset')
  await assertListed(ctx, instance, expected, absent)
  assert.equal(await valueOf(instance, 'message-history-search'), '')
  ctx.step('the reset brings the full list back')
}

/** Waits until every toast of the three kinds is gone from the screen. */
async function waitForToastsGone(ctx: ScenarioContext, instance: Instance) {
  await ctx.waitFor(
    'the toasts to be gone from the screen',
    async () =>
      (await errorToasts(instance)).length === 0 &&
      (await successToasts(instance)).length === 0 &&
      (await toastsOf(instance, WARNING_TOAST)).length === 0,
    { timeoutMs: TOASTS_GONE_MS },
  )
}

/** Asserts that every expected toast is listed with its kind, and the unexpected one is not. */
async function assertListed(
  ctx: ScenarioContext,
  instance: Instance,
  expected: Listed[],
  absent: string,
): Promise<void> {
  let last: Listed[] = []
  try {
    await ctx.waitFor('the kept toasts to be listed', async () => {
      last = await listed(instance)
      return expected.every((want) =>
        last.some(
          (entry) =>
            entry.kind === want.kind &&
            entry.text.includes(want.text) &&
            (want.source === undefined || entry.source === want.source) &&
            (want.origin === undefined || entry.text.includes(want.origin)),
        ),
      )
    })
  } catch (error) {
    throw new Error(
      `${String(error)}\nexpected ${JSON.stringify(expected)}\nlisted ${JSON.stringify(last, null, 2)}`,
      { cause: error },
    )
  }
  assert.ok(
    !last.some((entry) => entry.text.includes(absent)),
    `the toast of before the unlock is listed: ${JSON.stringify(last, null, 2)}`,
  )
  ctx.step('listed', JSON.stringify(last))
}

/** Opens the error toast's entry and asserts the log line written just before it stands among its
 * neighbours, the entry itself marked (quickstart M2). */
async function assertNeighbours(
  ctx: ScenarioContext,
  instance: Instance,
  error: string,
): Promise<void> {
  await ctx.waitFor('the error entry to open', () =>
    openEntry(instance, 'error', error),
  )
  let last: Neighbour[] = []
  try {
    await ctx.waitFor('the cause among the neighbours', async () => {
      last = await neighbours(instance)
      return (
        last.some((n) => n.source === 'log' && n.text.includes(CAUSE)) &&
        last.some((n) => n.current && n.source === 'toast')
      )
    })
  } catch (failure) {
    throw new Error(
      `${String(failure)}\nneighbours ${JSON.stringify(last, null, 2)}`,
      { cause: failure },
    )
  }
  ctx.step('the cause stands next to the error', JSON.stringify(last))
}

/** Drafts a ticket from the open entry and checks the preview shows the title, the environment
 * and the entry, before anything leaves (quickstart M5, FR-010a). The form itself is not opened. */
async function assertTicketPreview(
  ctx: ScenarioContext,
  instance: Instance,
  error: string,
): Promise<void> {
  await instance.click('message-history-ticket')
  let shown = { title: '', body: '' }
  try {
    await ctx.waitFor('the ticket preview', async () => {
      shown = await instance.exec<{ title: string; body: string }>(
        `const text = (hook) => document.querySelector('[data-testid="' + hook + '"]')?.textContent ?? ''; return { title: text('message-history-ticket-title'), body: text('message-history-ticket-link-body') }`,
      )
      const title = shown.title.replace(/^\[error\] /, '')
      return (
        shown.title.startsWith('[error] ') &&
        title.length > 0 &&
        error.startsWith(title) &&
        shown.body.includes('### Environment') &&
        shown.body.includes(title)
      )
    })
  } catch (failure) {
    throw new Error(`${String(failure)}\npreview ${JSON.stringify(shown)}`, {
      cause: failure,
    })
  }
  await instance.waitForDisplayed('message-history-ticket-public')
  await instance.waitForDisplayed('message-history-ticket-security')
  ctx.step('the ticket preview shows what will be shared', shown.title)
}

// Spec 117 quickstart M1, M2 and M4: every toast shown in an unlocked vault is kept and listed on
// "Meldungen" with its kind and text once it is gone from the screen, and still after a restart; the
// toast of a wrong passphrase, shown before the unlock, is not. The lines of the diagnostic log and
// the entries of an extension's log stand in the same list, and an opened entry shows the log line
// written just before it (a `console.warn` of the window, which the log keeps with the origin `ui`:
// the e2e cannot pick the damaged haex-vault 2.x file of spec 098 in the system's file dialog).
scenario(
  'message-history',
  { needs: { closeBehavior: 'exit' } },
  async (ctx) => {
    const { passphrase } = ctx.credentials()
    const changed = `${passphrase}-changed`
    const first = await ctx.startInstance()
    await createAndUnlock(first, { name: VAULT, passphrase })
    await lock(first)

    const second = await ctx.startInstance({ reusesRoot: first.root })
    await second.click(
      '[data-testid="landing-vault"] [data-testid="select-action"]',
    )
    await second.waitForDisplayed('unlock-passphrase')
    await typeChecked(second, 'unlock-passphrase', `${passphrase}-wrong`)
    await second.click('[type="submit"][form="unlock-form"]')
    const wrong = await ctx.waitFor(
      'the error toast of the wrong passphrase',
      async () => (await errorToasts(second))[0],
    )
    ctx.step('a wrong passphrase shows its toast', wrong)
    await typeChecked(second, 'unlock-passphrase', passphrase)
    await second.click('[type="submit"][form="unlock-form"]')
    await waitForWorkspace(second)
    ctx.step('unlocked')

    // An error and a success from the passphrase change, a warning from the speech model.
    await openSettings(second)
    const toPassword = await runAction(second, 'wm.tab.navigate', {
      to: '/general/basic/password',
      replace: true,
    })
    assert.ok(toPassword.ok, JSON.stringify(toPassword))
    await waitForLocation(second, 'general.basic.password')
    await typeChecked(second, 'password-change-current', `${passphrase}-not-it`)
    await typeChecked(second, 'password-change-new', changed)
    await typeChecked(second, 'password-change-repeat', changed)
    await second.exec('console.warn(arguments[0])', [CAUSE])
    await second.click('password-change-submit')
    const error = await ctx.waitFor(
      'the error toast of a wrong current passphrase',
      async () =>
        (await errorToasts(second)).find(
          (text) => text.trim() !== wrong.trim(),
        ),
    )
    assert.ok(error, 'password-change error toast was not found')
    await typeChecked(second, 'password-change-current', passphrase)
    await typeChecked(second, 'password-change-new', changed)
    await typeChecked(second, 'password-change-repeat', changed)
    await second.click('password-change-submit')
    const success = await ctx.waitFor(
      'the success toast of the change',
      async () => (await successToasts(second))[0],
    )
    unwrap(
      'emit',
      await second.invoke('plugin:event|emit', {
        event: 'tts-speech-model-fallback',
        payload: { reason: 'memory' },
      }),
    )
    const warning = await ctx.waitFor(
      'the warning toast of the speech model',
      async () => (await toastsOf(second, WARNING_TOAST))[0],
    )
    ctx.step('three toasts shown', JSON.stringify({ error, success, warning }))

    const probe = await install(second, fixture('e2e', 'probe'))
    await openFromLauncher(second, probe)
    await ctx.waitFor('the probe to write its log', async () => {
      const logged = await probeRequest(
        second,
        probe,
        'extension_logging_write',
        { level: 'error', message: EXTENSION_ERROR },
      ).catch(() => null)
      return logged !== null && logged.error === undefined
    })
    ctx.step('the extension wrote an error to its log')

    await waitForToastsGone(ctx, second)
    await openMessages(second)
    const expected: Listed[] = [
      { kind: 'error', text: error.trim() },
      { kind: 'success', text: success.trim() },
      { kind: 'warning', text: warning.trim() },
      { kind: 'warning', text: CAUSE, source: 'log' },
      {
        kind: 'error',
        text: EXTENSION_ERROR,
        source: 'extension',
        origin: probe.title,
      },
    ]
    await assertListed(ctx, second, expected, wrong.trim())
    ctx.step('the missed toasts are listed')
    await assertFilters(ctx, second, expected, wrong.trim())

    await lock(second)
    const third = await ctx.startInstance({ reusesRoot: first.root })
    unwrap(
      'open_instance',
      await third.invoke('open_instance', {
        args: { name: VAULT, passphrase: changed },
      }),
    )
    await third.navigate(
      `tauri://localhost/workspace/${encodeURIComponent(VAULT)}`,
    )
    await waitForWorkspace(third)
    await openMessages(third)
    await assertListed(ctx, third, expected, wrong.trim())
    ctx.step('still listed after a restart')
    await assertNeighbours(ctx, third, error.trim())
    await assertTicketPreview(ctx, third, error.trim())
  },
)
