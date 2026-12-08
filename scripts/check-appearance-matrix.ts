// Run with `node --test scripts/check-appearance*.ts`. Spec 035-appearance-and-fields, FR-016, FR-017,
// FR-022, SC-004: every colour field and the extreme values of a custom colour, in both colour
// schemes, against every pair of contracts/token-map.md — measured on the token strings the app
// writes, so rounding is part of the measurement.
import assert from 'node:assert/strict'
import test from 'node:test'
import {
  contrast,
  CONTROL_MIN,
  TEXT_MIN,
} from '../src/lib/appearance/contrast.ts'
import { derive } from '../src/lib/appearance/derive.ts'
import { oklchToRgb, parseOklch, toHex } from '../src/lib/appearance/oklch.ts'
import { BRAND_PRESETS, TINT_PRESETS } from '../src/lib/appearance/presets.ts'
import {
  DEFAULT_APPEARANCE,
  type Appearance,
  type ColorChoice,
  type Control,
} from '../src/lib/appearance/schema.ts'
import {
  BRAND_CONTROLS,
  CONTROL_PAIRS,
  SURFACES,
  TEXT_PAIRS,
  isBrandControl,
  type Scheme,
  type TokenName,
} from '../src/lib/appearance/tokens.ts'

const SCHEMES: Scheme[] = ['light', 'dark']

/** Hex values at the corners of what a user can pick: saturated hues every 15°, greys, black, white. */
function extremeHexes(): string[] {
  const hues = Array.from({ length: 24 }, (_, i) =>
    toHex(oklchToRgb({ l: 0.65, c: 0.4, h: i * 15 })),
  )
  return [
    ...hues,
    '#000000',
    '#ffffff',
    '#808080',
    '#ff0000',
    '#ffff00',
    '#00ffff',
    '#ff00ff',
    '#ffffaa',
  ]
}

function choicesFor(control: Control): ColorChoice[] {
  const presets = isBrandControl(control) ? BRAND_PRESETS : TINT_PRESETS
  return [
    ...presets.map((preset) => ({ preset: preset.id })),
    ...extremeHexes().map((custom) => ({ custom })),
  ]
}

function measure(appearance: Appearance, scheme: Scheme, label: string) {
  const { tokens } = derive(appearance, scheme)
  const color = (name: TokenName) => {
    const parsed = parseOklch(tokens[name])
    assert.ok(parsed, `${label} ${scheme}: --${name} is ${tokens[name]}`)
    return parsed
  }
  const failures: string[] = []
  for (const [pairs, minimum] of [
    [TEXT_PAIRS, TEXT_MIN],
    [CONTROL_PAIRS, CONTROL_MIN],
  ] as const) {
    for (const [fg, bg] of pairs) {
      const ratio = contrast(color(fg), color(bg))
      if (ratio < minimum) {
        failures.push(
          `${label} ${scheme}: --${fg} on --${bg} is ${ratio.toFixed(2)}, below ${minimum}`,
        )
      }
    }
  }
  return failures
}

test('the defaults reach the limits in both schemes', () => {
  const failures = SCHEMES.flatMap((scheme) =>
    measure(DEFAULT_APPEARANCE, scheme, 'default'),
  )
  assert.deepEqual(failures, [])
})

for (const control of [
  'primary',
  'secondary',
  'tertiary',
  'window',
  'container',
  'text',
  'component',
] as const) {
  test(`every ${control} colour field and extreme custom colour reaches the limits`, () => {
    const failures: string[] = []
    for (const choice of choicesFor(control)) {
      for (const scheme of SCHEMES) {
        failures.push(
          ...measure(
            { ...DEFAULT_APPEARANCE, [control]: choice },
            scheme,
            `${control} ${JSON.stringify(choice)}`,
          ),
        )
      }
    }
    assert.deepEqual(failures, [])
  })
}

test('all four tints at the extreme at once, for three hues, keep every pair readable', () => {
  const failures: string[] = []
  const stops = ['#ff0000', '#00ff00', '#0000ff']
  const grey = ['#000000', '#ffffff']
  for (const brand of [...stops, ...grey]) {
    for (const tint of [...stops, ...grey, '#ffff00', '#ff00ff']) {
      for (const scheme of SCHEMES) {
        failures.push(
          ...measure(
            {
              ...DEFAULT_APPEARANCE,
              primary: { custom: brand },
              secondary: { custom: brand },
              tertiary: { custom: brand },
              window: { custom: tint },
              container: { custom: tint },
              text: { custom: tint },
              component: { custom: tint },
            },
            scheme,
            `all ${tint} brand ${brand}`,
          ),
        )
      }
    }
  }
  assert.deepEqual(failures, [])
})

// Spec 041-dark-mode-input-contrast (FR-001, FR-002): an input's border (`--input`) stands out from
// every surface in the dark scheme at least as much as in the light scheme, which users read well.
// Before the fix the dark border was 1.19:1 on the card and 1.00:1 on muted, under light's 1.22 and
// 1.15. Neither scheme reaches the 3:1 of WCAG 1.4.11 yet; see the spec's research.md.
test('the dark input border stands out from every surface at least as much as the light one', () => {
  const failures: string[] = []
  for (const choice of choicesFor('component').slice(0, TINT_PRESETS.length)) {
    const appearance = { ...DEFAULT_APPEARANCE, component: choice }
    const light = derive(appearance, 'light').tokens
    const dark = derive(appearance, 'dark').tokens
    for (const surface of SURFACES) {
      const ratio = (tokens: Record<TokenName, string>) =>
        contrast(parseOklch(tokens.input)!, parseOklch(tokens[surface])!)
      if (ratio(dark) < ratio(light)) {
        failures.push(
          `component ${JSON.stringify(choice)}: --input on --${surface} is ${ratio(dark).toFixed(2)} dark, ${ratio(light).toFixed(2)} light`,
        )
      }
    }
  }
  assert.deepEqual(failures, [])
})

test('text and component tints change only their own tokens', () => {
  const base = derive(DEFAULT_APPEARANCE, 'light').tokens
  const warmText = derive(
    { ...DEFAULT_APPEARANCE, text: { preset: 'warm' } },
    'light',
  ).tokens
  assert.notEqual(warmText.foreground, base.foreground)
  assert.equal(warmText.background, base.background)
  assert.equal(warmText.muted, base.muted)
  const violetComponent = derive(
    { ...DEFAULT_APPEARANCE, component: { preset: 'violet' } },
    'light',
  ).tokens
  for (const name of ['muted', 'hover', 'sidebar-hover', 'input', 'border']) {
    assert.notEqual(
      violetComponent[name as TokenName],
      base[name as TokenName],
      name,
    )
  }
  assert.equal(violetComponent.background, base.background)
  assert.equal(violetComponent.card, base.card)
  assert.equal(violetComponent.foreground, base.foreground)
  // A component tint never reaches a brand role (spec 115, spec 116).
  for (const name of BRAND_TOKENS) {
    assert.equal(violetComponent[name], base[name], name)
  }
})

const BRAND_TOKENS = [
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
] as const

test('no token of the old neutral meaning is derived, the brand tokens are (spec 115, spec 116)', () => {
  for (const scheme of ['light', 'dark'] as const) {
    const names = Object.keys(derive(DEFAULT_APPEARANCE, scheme).tokens)
    assert.equal(names.length, 27, `${scheme}: 27 tokens`)
    for (const name of BRAND_TOKENS) {
      assert.ok(names.includes(name), `${scheme}: ${name}`)
    }
    for (const old of [
      'accent',
      'accent-foreground',
      'sidebar-accent',
      'sidebar-accent-foreground',
    ]) {
      assert.ok(!names.includes(old), `${scheme}: ${old}`)
    }
    for (const name of [
      'hover',
      'hover-foreground',
      'sidebar-hover',
      'sidebar-hover-foreground',
    ]) {
      assert.ok(names.includes(name), `${scheme}: ${name}`)
    }
  }
})

test('the window hint is not part of the tokens', () => {
  for (const scheme of SCHEMES) {
    assert.deepEqual(
      derive({ ...DEFAULT_APPEARANCE, windowHint: true }, scheme),
      derive(DEFAULT_APPEARANCE, scheme),
    )
  }
})

test('a brand preset reports no adjustment; a custom primary reports its lightness change', () => {
  for (const control of BRAND_CONTROLS) {
    for (const preset of BRAND_PRESETS) {
      for (const scheme of SCHEMES) {
        const { adjustments } = derive(
          { ...DEFAULT_APPEARANCE, [control]: { preset: preset.id } },
          scheme,
        )
        assert.deepEqual(adjustments, [], `${control} ${preset.id} ${scheme}`)
      }
    }
  }
  const light = derive(
    { ...DEFAULT_APPEARANCE, primary: { custom: '#ffffaa' } },
    'light',
  )
  assert.deepEqual(light.adjustments, [
    { control: 'primary', kind: 'lightness', reason: 'brand-contrast' },
  ])
  // The stored choice is not touched by the adjustment: the same input gives the same output.
  assert.deepEqual(
    derive({ ...DEFAULT_APPEARANCE, primary: { custom: '#ffffaa' } }, 'light'),
    light,
  )
  // A light custom secondary is readable with the dark text as it is: no adjustment, and its label is dark.
  const secondary = derive(
    { ...DEFAULT_APPEARANCE, secondary: { custom: '#ffe680' } },
    'light',
  )
  assert.deepEqual(secondary.adjustments, [])
  assert.equal(secondary.tokens['secondary-foreground'], 'oklch(0.145 0 0)')
})

test('window and container tints change only their own surfaces', () => {
  const base = derive(DEFAULT_APPEARANCE, 'light').tokens
  const warmWindow = derive(
    { ...DEFAULT_APPEARANCE, window: { preset: 'warm' } },
    'light',
  ).tokens
  assert.notEqual(warmWindow.background, base.background)
  assert.equal(warmWindow.card, base.card)
  const violetContainer = derive(
    { ...DEFAULT_APPEARANCE, container: { preset: 'violet' } },
    'light',
  ).tokens
  assert.equal(violetContainer.background, base.background)
  for (const name of ['card', 'popover', 'sidebar'] as const) {
    assert.notEqual(violetContainer[name], base[name], name)
  }
})

test('a brand role keeps its hue in both schemes and is derived in lightness for each', () => {
  for (const control of BRAND_CONTROLS) {
    for (const preset of BRAND_PRESETS.filter((p) => p.c > 0)) {
      const appearance = {
        ...DEFAULT_APPEARANCE,
        [control]: { preset: preset.id },
      }
      const light = parseOklch(derive(appearance, 'light').tokens[control])!
      const dark = parseOklch(derive(appearance, 'dark').tokens[control])!
      assert.equal(light.h, dark.h, `${control} ${preset.id}`)
      assert.notEqual(light.l, dark.l, `${control} ${preset.id}`)
    }
  }
})

test('reset: the default appearance derives the same as the default tokens', () => {
  for (const scheme of SCHEMES) {
    assert.deepEqual(
      derive({ ...DEFAULT_APPEARANCE }, scheme),
      derive(DEFAULT_APPEARANCE, scheme),
    )
  }
})
