import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { runAction } from '../lib/settings.ts'
import type { FlowInstance } from '../lib/flows.ts'

// Spec 115 (the move to the renamed neutral tokens), SC-001, FR-003, FR-004: the neutral tokens are
// painted under their new names (`muted`, `hover`, `sidebar-hover`, with their foregrounds), the
// component tint drives them and never reaches a brand role. With `NEUTRAL_BASELINE_FILE` (the painted
// values of the old names, taken on a build from before the rename) the new values must equal them.
const NAMES = [
  'background',
  'foreground',
  'card',
  'card-foreground',
  'popover',
  'popover-foreground',
  'sidebar',
  'sidebar-foreground',
  'muted',
  'muted-foreground',
  'hover',
  'hover-foreground',
  'sidebar-hover',
  'sidebar-hover-foreground',
  'input',
  'border',
  'sidebar-border',
  'primary',
  'secondary',
  'tertiary',
]

// The new name and the old name it replaces, for the baseline. The old neutral `secondary` is `muted`
// now (the new `secondary` is a brand role); its foreground has no successor and is not compared.
const OLD_NAME: Record<string, string> = {
  hover: 'accent',
  'hover-foreground': 'accent-foreground',
  'sidebar-hover': 'sidebar-accent',
  'sidebar-hover-foreground': 'sidebar-accent-foreground',
}

const GRAB = `const names = ${JSON.stringify(NAMES)}
  const out = {}
  for (const name of names) {
    const el = document.createElement('div')
    el.style.background = 'var(--' + name + ')'
    document.body.appendChild(el)
    out[name] = getComputedStyle(el).backgroundColor
    el.remove()
  }
  return JSON.stringify(out)`

type Painted = Record<string, string>

/** `oklch(0.97 0.006 240)` and `oklch(0.970000 0.006 240.0)` are the same colour; compare to six places. */
const six = (value: string) =>
  value.replace(/-?\d+(\.\d+)?/g, (n) => String(Number(Number(n).toFixed(6))))

async function painted(page: FlowInstance): Promise<Painted> {
  return JSON.parse(await page.exec<string>(GRAB)) as Painted
}

async function inScheme(page: FlowInstance, scheme: 'light' | 'dark') {
  await runAction(page, 'settings.appearance.setColorScheme', { scheme })
  await new Promise((resolve) => setTimeout(resolve, 800))
}

scenario('neutral-tokens-equal', { timeoutMs: 300_000 }, async (ctx) => {
  const group = await ctx.group({ users: { anna: ['laptop'] } })
  const page = group.device('anna/laptop').page
  // Unset: invariants only. Set (by `NEUTRAL_BASELINE_FILE` through the runner): every state and name is compared.
  const baseline = process.env.NEUTRAL_BASELINE
    ? (JSON.parse(process.env.NEUTRAL_BASELINE) as Record<
        string,
        Record<string, string>
      >)
    : null
  const states: Record<string, Painted> = {}

  for (const state of ['default', 'tinted']) {
    if (state === 'tinted') {
      const answer = await runAction(page, 'settings.appearance.set', {
        window: { preset: 'cool' },
        container: { preset: 'violet' },
        component: { preset: 'green' },
        text: { preset: 'warm' },
      })
      assert.ok(answer.ok, 'the tints are accepted')
    }
    for (const scheme of ['light', 'dark'] as const) {
      await inScheme(page, scheme)
      const now = await painted(page)
      states[`${state}/${scheme}`] = now
      // `hover` and `muted` are the same grey in the defaults and share their tint, as the old
      // `accent`, `secondary` and `muted` did; the brand `secondary` is a colour of its own.
      assert.equal(
        six(now.hover!),
        six(now.muted!),
        `${state}/${scheme}: hover is muted`,
      )
      assert.notEqual(
        six(now.secondary!),
        six(now.muted!),
        `${state}/${scheme}: secondary is a brand role`,
      )
      if (!baseline) continue
      // A baseline that is supplied must be usable: an empty or partial one would compare nothing.
      const before = baseline[`${state}/${scheme}`]
      assert.ok(before, `the baseline has no ${state}/${scheme}`)
      for (const name of NAMES) {
        if (['primary', 'secondary', 'tertiary'].includes(name)) continue
        const old = OLD_NAME[name] ?? name
        assert.ok(before[old], `${state}/${scheme}: the baseline has no ${old}`)
        assert.equal(
          six(now[name]!),
          six(before[old]!),
          `${state}/${scheme}: ${name} (was ${old})`,
        )
      }
      // The old neutral `secondary` is `muted` now.
      assert.ok(
        before.secondary,
        `${state}/${scheme}: the baseline has no secondary`,
      )
      assert.equal(
        six(now.muted!),
        six(before.secondary),
        `${state}/${scheme}: muted (was secondary)`,
      )
    }
  }

  // The component tint drives the neutral tokens and never a brand role (FR-004, US2).
  for (const scheme of ['light', 'dark'] as const) {
    const plain = states[`default/${scheme}`]!
    const tinted = states[`tinted/${scheme}`]!
    for (const name of ['muted', 'hover', 'sidebar-hover', 'input', 'border']) {
      assert.notEqual(
        six(tinted[name]!),
        six(plain[name]!),
        `${scheme}: the component tint changes ${name}`,
      )
    }
    for (const name of ['secondary', 'tertiary']) {
      assert.equal(
        six(tinted[name]!),
        six(plain[name]!),
        `${scheme}: the tints leave ${name} alone`,
      )
    }
  }
  ctx.step(
    `neutral tokens painted under the new names${process.env.NEUTRAL_BASELINE ? ', equal to the baseline' : ''}`,
  )
})
