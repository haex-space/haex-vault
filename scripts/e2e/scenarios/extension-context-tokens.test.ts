import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import type { FlowInstance } from '../lib/flows.ts'
import type { Page } from '../lib/page.ts'
import { theme } from '../lib/appearance.ts'
import { runAction } from '../lib/settings.ts'
import {
  fixture,
  inFrame,
  install,
  openFromLauncher,
  probeRequest,
  type InstalledExtension,
} from '../lib/extensions.ts'

// Spec 108 (host sends the colour tokens to extension frames), T018 and quickstart 1 and 3: an open
// extension's context carries `tokens`; changing a brand colour or the colour scheme reaches it as
// `haextension:context:changed` with the values haex-vault itself shows (renamed neutral names
// included); a context asked for afterwards holds the same map; resetting the appearance sends the
// default values. The probe only records what the host sends, it applies nothing.

interface Context {
  theme?: string
  tokens?: Record<string, string>
}

interface FrameEvent {
  type: string
  data: { context?: Context }
}

type Instance = Page & FlowInstance

async function events(page: Instance, probe: InstalledExtension) {
  return inFrame<FrameEvent[]>(
    page,
    probe,
    `return JSON.parse(JSON.stringify(window.probe.events))`,
  )
}

/** The newest context the probe was told about, or null before the first change. */
async function lastContext(
  page: Instance,
  probe: InstalledExtension,
): Promise<Context | null> {
  const changes = (await events(page, probe)).filter(
    (e) => e.type === 'haextension:context:changed',
  )
  return changes.at(-1)?.data.context ?? null
}

async function contextNow(
  page: Instance,
  probe: InstalledExtension,
): Promise<Context> {
  const answer = await probeRequest(page, probe, 'extension_context_get', {})
  assert.equal(answer.error, undefined, JSON.stringify(answer))
  return answer.result as Context
}

scenario('extension-context-tokens', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const device = group.device('anna/laptop')
  const page = device.page

  const probe = await install(page, fixture('e2e', 'probe'))
  await openFromLauncher(page, probe)
  await ctx.waitFor(
    'the probe to be ready',
    () =>
      inFrame<boolean>(
        page,
        probe,
        `return document.documentElement.dataset.probeReady === '1'`,
      ).catch(() => false),
    { timeoutMs: 20_000 },
  )

  const first = await contextNow(page, probe)
  assert.equal(typeof first.tokens, 'object', JSON.stringify(first))
  assert.equal(
    first.tokens?.['--primary'],
    await theme(page, '--primary'),
    'the first context already holds the values the host shows',
  )
  ctx.step('the context carries the tokens from the start')

  // A light scheme and a blue accent: the probe hears of it with haex-vault's own values.
  assert.ok(
    (
      await runAction(page, 'settings.appearance.setColorScheme', {
        scheme: 'light',
      })
    ).ok,
  )
  assert.ok(
    (
      await runAction(page, 'settings.appearance.set', {
        primary: { preset: 'blue' },
      })
    ).ok,
  )
  const primary = await theme(page, '--primary')
  assert.ok(primary.startsWith('oklch('), `the host shows ${primary}`)
  await ctx.waitFor(
    'the probe to hear of the blue accent',
    async () =>
      (await lastContext(page, probe))?.tokens?.['--primary'] === primary,
    { timeoutMs: 10_000 },
  )
  const sent = (await lastContext(page, probe))!.tokens!
  assert.equal(sent['--primary'], primary, 'the accent as the host shows it')
  assert.equal(
    sent['--hover'],
    await theme(page, '--hover'),
    "the host's hover is sent as it is",
  )
  assert.equal(sent['--background'], await theme(page, '--background'))
  for (const name of Object.keys(sent)) {
    assert.match(name, /^--[a-z0-9-]+$/, `token key ${name}`)
  }
  for (const old of ['--accent', '--accent-foreground', '--sidebar-accent']) {
    assert.ok(!(old in sent), `${old} is not sent`)
  }
  // The two further brand roles are sent with the values the host shows (spec 116, FR-009).
  for (const name of [
    '--secondary',
    '--secondary-foreground',
    '--tertiary',
    '--tertiary-foreground',
  ]) {
    assert.equal(
      sent[name],
      await theme(page, name),
      `${name} as the host shows it`,
    )
  }
  assert.equal(Object.keys(sent).length, 27, 'all 27 names of the layer')
  assert.deepEqual(
    (await contextNow(page, probe)).tokens,
    sent,
    'a context asked for afterwards holds the same map',
  )
  ctx.step('a primary change reaches the probe with the host values')

  // A change of the tertiary reaches the frame within a second and moves no other entry (spec 116, US4).
  const beforeTertiary = (await lastContext(page, probe))!.tokens!
  assert.ok(
    (
      await runAction(page, 'settings.appearance.set', {
        tertiary: { preset: 'teal' },
      })
    ).ok,
  )
  const tertiary = await theme(page, '--tertiary')
  assert.notEqual(tertiary, beforeTertiary['--tertiary'])
  await ctx.waitFor(
    'the probe to hear of the tertiary',
    async () =>
      (await lastContext(page, probe))?.tokens?.['--tertiary'] === tertiary,
    { fixed: true, timeoutMs: 1_000 },
  )
  const afterTertiary = (await lastContext(page, probe))!.tokens!
  for (const name of Object.keys(afterTertiary)) {
    if (name === '--tertiary' || name === '--tertiary-foreground') continue
    assert.equal(
      afterTertiary[name],
      beforeTertiary[name],
      `${name} is unchanged`,
    )
  }
  ctx.step('a tertiary change reaches the probe and moves nothing else')

  // The dark scheme changes the values; the theme name follows.
  assert.ok(
    (
      await runAction(page, 'settings.appearance.setColorScheme', {
        scheme: 'dark',
      })
    ).ok,
  )
  await ctx.waitFor(
    'the probe to hear of the dark scheme with its tokens',
    async () => {
      const c = await lastContext(page, probe)
      return c?.theme === 'dark' && c.tokens?.['--primary'] !== primary
    },
    { timeoutMs: 10_000 },
  )
  const dark = (await lastContext(page, probe))!
  assert.equal(dark.tokens!['--primary'], await theme(page, '--primary'))
  assert.equal(dark.tokens!['--background'], await theme(page, '--background'))
  ctx.step('the colour scheme reaches the probe with its tokens')

  // A burst of changes (a dragged control): the last value is never lost.
  let last = ''
  for (const hex of [
    '#aa3311',
    '#bb4411',
    '#cc5511',
    '#dd6611',
    '#ee7711',
    '#ff8811',
    '#ee9911',
    '#ddaa11',
  ]) {
    assert.ok(
      (
        await runAction(page, 'settings.appearance.set', {
          primary: { custom: hex },
        })
      ).ok,
    )
    last = await theme(page, '--primary')
  }
  await ctx.waitFor(
    'the probe to end on the last value of the burst',
    async () =>
      (await lastContext(page, probe))?.tokens?.['--primary'] === last,
    { timeoutMs: 10_000 },
  )
  ctx.step('a burst ends on the last value')

  // Reset: the defaults apply again (not an empty map: the appearance is still active), and the probe
  // gets the default values the host shows.
  assert.ok((await runAction(page, 'settings.appearance.reset')).ok)
  const defaults = await theme(page, '--primary')
  assert.notEqual(defaults, last, 'the reset changed the primary')
  await ctx.waitFor(
    'the probe to hear of the reset',
    async () =>
      (await lastContext(page, probe))?.tokens?.['--primary'] === defaults,
    { timeoutMs: 10_000 },
  )
  assert.equal((await contextNow(page, probe)).tokens?.['--primary'], defaults)
  ctx.step('a reset reaches the probe with the default values')
})
