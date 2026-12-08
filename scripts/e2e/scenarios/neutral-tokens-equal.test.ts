import assert from 'node:assert/strict'
import { scenario } from '../lib/scenario.ts'
import { runAction } from '../lib/settings.ts'
import type { FlowInstance } from '../lib/flows.ts'

// Spec 115 and spec 116 (the neutral tokens under their new names; the brand roles as controls), SC-001,
// SC-002: every token the host paints. With `NEUTRAL_BASELINE_FILE` (the painted values of a build from
// before the change, same names) every token except the two brand roles added by spec 116 is equal to
// it; the two roles carry the values of the layer's theme; a brand control moves only its own tokens.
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
  'primary-foreground',
  'ring',
  'sidebar-primary',
  'sidebar-primary-foreground',
  'sidebar-ring',
  'secondary',
  'secondary-foreground',
  'tertiary',
  'tertiary-foreground',
]

/** The brand roles the appearance did not derive before spec 116: no baseline value exists for them. */
const NEW_BRAND = [
  'secondary',
  'secondary-foreground',
  'tertiary',
  'tertiary-foreground',
]

/** Their values in the layer's `theme.css` (`:root` and `.dark`), the defaults of the appearance. */
const LAYER_BRAND: Record<'light' | 'dark', Record<string, string>> = {
  light: {
    secondary: 'oklch(0.62 0.21 322)',
    'secondary-foreground': 'oklch(0.145 0 0)',
    tertiary: 'oklch(0.84 0.17 90)',
    'tertiary-foreground': 'oklch(0.145 0 0)',
  },
  dark: {
    secondary: 'oklch(0.74 0.2 322)',
    'secondary-foreground': 'oklch(0.145 0 0)',
    tertiary: 'oklch(0.86 0.16 90)',
    'tertiary-foreground': 'oklch(0.145 0 0)',
  },
}

/** What each brand control moves (contracts/token-map.md). */
const OWN_TOKENS: Record<string, string[]> = {
  primary: [
    'primary',
    'primary-foreground',
    'ring',
    'sidebar-primary',
    'sidebar-primary-foreground',
    'sidebar-ring',
  ],
  secondary: ['secondary', 'secondary-foreground'],
  tertiary: ['tertiary', 'tertiary-foreground'],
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
      // `hover` and `muted` are the same grey in the defaults and share their tint; the brand
      // `secondary` is a colour of its own.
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
      // The two new roles are the layer's own colours at the defaults, tinted or not (SC-002).
      for (const name of NEW_BRAND) {
        assert.equal(
          six(now[name]!),
          six(LAYER_BRAND[scheme][name]!),
          `${state}/${scheme}: ${name} is the layer's`,
        )
      }
      if (!baseline) continue
      // A baseline that is supplied must be usable: an empty or partial one would compare nothing.
      const before = baseline[`${state}/${scheme}`]
      assert.ok(before, `the baseline has no ${state}/${scheme}`)
      for (const name of NAMES) {
        if (NEW_BRAND.includes(name)) continue
        assert.ok(
          before[name],
          `${state}/${scheme}: the baseline has no ${name}`,
        )
        assert.equal(
          six(now[name]!),
          six(before[name]!),
          `${state}/${scheme}: ${name}`,
        )
      }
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
  // A brand control moves its own tokens and no other (spec 116, US1), in both schemes.
  for (const scheme of ['light', 'dark'] as const) {
    await inScheme(page, scheme)
    for (const [control, choice, back] of [
      ['secondary', 'teal', 'fuchsia'],
      ['tertiary', 'green', 'gold'],
      ['primary', 'blue', 'sky'],
    ] as const) {
      const before = await painted(page)
      const changed = await runAction(page, 'settings.appearance.set', {
        [control]: { preset: choice },
      })
      assert.ok(changed.ok, `${control} ${choice} is accepted`)
      const after = await painted(page)
      const moved = NAMES.filter(
        (name) => six(after[name]!) !== six(before[name]!),
      )
      assert.ok(
        moved.includes(control),
        `${scheme}: ${control} changed to ${choice}`,
      )
      assert.deepEqual(
        moved.filter((name) => !OWN_TOKENS[control]!.includes(name)),
        [],
        `${scheme}: ${control} moved only its own tokens`,
      )
      const restored = await runAction(page, 'settings.appearance.set', {
        [control]: { preset: back },
      })
      assert.ok(restored.ok)
    }
  }
  ctx.step(
    `all tokens painted, brand roles at the layer's values${process.env.NEUTRAL_BASELINE ? ', the rest equal to the baseline' : ''}`,
  )
})
