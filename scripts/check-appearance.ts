// Run with `node --test scripts/check-appearance*.ts`. Spec 035-appearance-and-fields: the colour
// maths, the stored appearance, the colour fields and the defaults in `tailwind.css` (the contrast of
// every colour field is in `check-appearance-matrix.ts`, the file in `check-appearance-file.ts`).
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { contrast, contrastRgb } from '../src/lib/appearance/contrast.ts'
import { derive } from '../src/lib/appearance/derive.ts'
import {
  formatOklch,
  mapToGamut,
  oklchToRgb,
  parseHex,
  parseOklch,
  rgbToOklch,
  toHex,
} from '../src/lib/appearance/oklch.ts'
import {
  BRAND_PRESETS,
  TINT_PRESETS,
  presetKey,
} from '../src/lib/appearance/presets.ts'
import {
  DEFAULT_APPEARANCE,
  parseAppearance,
  serializeAppearance,
} from '../src/lib/appearance/schema.ts'
import {
  TOKEN_NAMES,
  TOKEN_CONTROL,
  type Scheme,
} from '../src/lib/appearance/tokens.ts'

const close = (actual: number, expected: number, tolerance = 0.002) =>
  assert.ok(
    Math.abs(actual - expected) <= tolerance,
    `${actual} is not within ${tolerance} of ${expected}`,
  )

test('colour maths: known colours and the round trip', () => {
  const white = rgbToOklch(parseHex('#ffffff')!)
  close(white.l, 1)
  close(white.c, 0)
  const black = rgbToOklch(parseHex('#000000')!)
  close(black.l, 0)
  const cyan = rgbToOklch(parseHex('#00ffff')!)
  close(cyan.l, 0.905, 0.005)
  close(cyan.h, 195, 2)
  for (const hex of ['#00b3a4', '#336699', '#ffcc00', '#808080', '#ff0000']) {
    assert.equal(toHex(oklchToRgb(rgbToOklch(parseHex(hex)!))), hex)
  }
  assert.equal(parseHex('#12'), null)
  assert.equal(parseHex('00ffff'), null)
  assert.equal(parseHex('#00ffgg'), null)
})

test('gamut mapping keeps lightness and hue and lowers chroma', () => {
  const mapped = mapToGamut({ l: 0.65, c: 0.4, h: 180 })
  assert.equal(mapped.l, 0.65)
  assert.equal(mapped.h, 180)
  assert.ok(mapped.c > 0.05 && mapped.c < 0.4)
  assert.deepEqual(mapToGamut({ l: 0.5, c: 0.02, h: 60 }), {
    l: 0.5,
    c: 0.02,
    h: 60,
  })
})

test('oklch text round trip: three decimals, grey hue 0', () => {
  assert.equal(
    formatOklch({ l: 0.65, c: 0.17, h: 180 }),
    'oklch(0.65 0.17 180)',
  )
  assert.equal(formatOklch({ l: 0.955, c: 0, h: 123 }), 'oklch(0.955 0 0)')
  assert.deepEqual(parseOklch('oklch(0.7 0.127 180)'), {
    l: 0.7,
    c: 0.127,
    h: 180,
  })
  assert.equal(parseOklch('rgb(0 0 0)'), null)
})

test('WCAG contrast of known pairs', () => {
  close(contrastRgb([0, 0, 0], [1, 1, 1]), 21, 0.01)
  close(contrastRgb([0.5, 0.5, 0.5], [0.5, 0.5, 0.5]), 1, 0.001)
  close(contrast({ l: 0, c: 0, h: 0 }, { l: 1, c: 0, h: 0 }), 21, 0.01)
})

test('parseAppearance: lenient (FR-020)', () => {
  assert.deepEqual(parseAppearance(null), DEFAULT_APPEARANCE)
  assert.deepEqual(parseAppearance('not json'), DEFAULT_APPEARANCE)
  assert.deepEqual(parseAppearance('[]'), DEFAULT_APPEARANCE)
  assert.deepEqual(parseAppearance('{"v":2}'), DEFAULT_APPEARANCE)
  assert.deepEqual(parseAppearance('{"v":3}'), DEFAULT_APPEARANCE)
  // One invalid field falls back to its own default and the others stay.
  const mixed = parseAppearance(
    JSON.stringify({
      v: 2,
      primary: { preset: 'blue' },
      secondary: { preset: 'sky' },
      tertiary: { preset: 'rose' },
      window: { preset: 'nope' },
      container: { custom: '#ABCDEF' },
      text: { custom: '#12' },
      component: { preset: 'warm', extra: 1 },
      windowHint: 'yes',
      unknown: true,
    }),
  )
  assert.deepEqual(mixed, {
    v: 2,
    primary: { preset: 'blue' },
    secondary: { preset: 'sky' },
    tertiary: DEFAULT_APPEARANCE.tertiary,
    window: DEFAULT_APPEARANCE.window,
    container: { custom: '#abcdef' },
    text: DEFAULT_APPEARANCE.text,
    component: DEFAULT_APPEARANCE.component,
    windowHint: false,
  })
  // The brand rows and the tint row differ: `rose` is a tint, not a brand colour.
  assert.deepEqual(
    parseAppearance('{"v":2,"primary":{"preset":"rose"}}').primary,
    DEFAULT_APPEARANCE.primary,
  )
})

test('parseAppearance reads version 1: `accent` becomes `primary` (spec 116, FR-005)', () => {
  // A value as the build before the rename stored it.
  const stored =
    '{"v":1,"accent":{"preset":"blue"},"window":{"preset":"warm"},"container":{"preset":"cool"},"text":{"preset":"cool"},"component":{"custom":"#336699"},"windowHint":true}'
  assert.deepEqual(parseAppearance(stored), {
    v: 2,
    primary: { preset: 'blue' },
    secondary: DEFAULT_APPEARANCE.secondary,
    tertiary: DEFAULT_APPEARANCE.tertiary,
    window: { preset: 'warm' },
    container: { preset: 'cool' },
    text: { preset: 'cool' },
    component: { custom: '#336699' },
    windowHint: true,
  })
  // A version 1 value without `accent`, or with an invalid one, has the default primary.
  assert.deepEqual(
    parseAppearance('{"v":1}').primary,
    DEFAULT_APPEARANCE.primary,
  )
  assert.deepEqual(
    parseAppearance('{"v":1,"accent":{"preset":"nope"}}').primary,
    DEFAULT_APPEARANCE.primary,
  )
  // Version 1 does not know the new roles: a stray `secondary` is ignored.
  assert.deepEqual(
    parseAppearance('{"v":1,"secondary":{"preset":"teal"}}').secondary,
    DEFAULT_APPEARANCE.secondary,
  )
  // Both names in one version 2 value: the newer name wins.
  assert.deepEqual(
    parseAppearance(
      '{"v":2,"accent":{"preset":"red"},"primary":{"preset":"green"}}',
    ).primary,
    { preset: 'green' },
  )
  assert.deepEqual(
    parseAppearance(
      '{"v":1,"accent":{"preset":"red"},"primary":{"preset":"green"}}',
    ).primary,
    { preset: 'green' },
  )
  // An old value is written back in the new shape.
  const again = JSON.parse(serializeAppearance(parseAppearance(stored)))
  assert.equal(again.v, 2)
  assert.deepEqual(again.primary, { preset: 'blue' })
  assert.equal('accent' in again, false)
})

test('serialize keeps known fields in a fixed order and round-trips', () => {
  const appearance = {
    ...DEFAULT_APPEARANCE,
    primary: { custom: '#336699' },
    secondary: { preset: 'teal' },
    tertiary: { custom: '#aa8800' },
    windowHint: true,
  }
  assert.deepEqual(parseAppearance(serializeAppearance(appearance)), appearance)
  assert.deepEqual(Object.keys(JSON.parse(serializeAppearance(appearance))), [
    'v',
    'primary',
    'secondary',
    'tertiary',
    'window',
    'container',
    'text',
    'component',
    'windowHint',
  ])
})

type Locale = { [key: string]: Locale | string }
const locale = (name: string): Locale =>
  JSON.parse(readFileSync(`src/i18n/locales/${name}.json`, 'utf8'))
const lookup = (tree: Locale, key: string): unknown =>
  key.split('.').reduce<unknown>((node, part) => {
    return typeof node === 'object' && node !== null
      ? (node as Locale)[part]
      : undefined
  }, tree)

test('every colour field has a name in German and English; ids are unique', () => {
  for (const row of [BRAND_PRESETS, TINT_PRESETS]) {
    assert.equal(new Set(row.map((preset) => preset.id)).size, row.length)
  }
  const ids = new Set([...BRAND_PRESETS, ...TINT_PRESETS].map((p) => p.id))
  for (const name of ['de', 'en']) {
    const tree = locale(name)
    for (const id of ids) {
      assert.equal(
        typeof lookup(tree, presetKey(id)),
        'string',
        `${name}: ${presetKey(id)}`,
      )
    }
  }
  assert.equal(BRAND_PRESETS[0]!.id, 'sky')
  // The two presets that reproduce the layer's defaults (spec 116, FR-003).
  for (const id of ['fuchsia', 'gold']) {
    assert.ok(
      BRAND_PRESETS.some((preset) => preset.id === id),
      id,
    )
  }
})

/** The `--name: oklch(...)` declarations of the first block that starts with `selector`. */
function declarations(css: string, selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  assert.ok(start >= 0, `no ${selector} block in the layer's theme.css`)
  const block = css.slice(start, css.indexOf('\n}', start))
  return Object.fromEntries(
    [...block.matchAll(/--([a-z-]+):\s*(oklch\([^)]*\))/g)].map((m) => [
      m[1]!,
      m[2]!,
    ]),
  )
}

// The defaults live in the UI layer's theme (spec 115); the host's stylesheet imports it.
test("derive(default) is exactly the default tokens of the layer's theme.css, in both schemes", () => {
  const css = readFileSync(
    'node_modules/@haex-space/ui/assets/css/theme.css',
    'utf8',
  )
  const blocks: Record<Scheme, Record<string, string>> = {
    light: declarations(css, ':root'),
    dark: declarations(css, '.dark'),
  }
  for (const scheme of ['light', 'dark'] as const) {
    const { tokens, adjustments } = derive(DEFAULT_APPEARANCE, scheme)
    assert.deepEqual(
      adjustments,
      [],
      `${scheme}: the defaults need no adjustment`,
    )
    for (const name of TOKEN_NAMES) {
      const expected = parseOklch(blocks[scheme][name] ?? '')
      assert.ok(
        expected,
        `${scheme}: --${name} is missing in the layer's theme.css`,
      )
      assert.equal(
        tokens[name],
        formatOklch(expected),
        `${scheme}: --${name} (${TOKEN_CONTROL[name]})`,
      )
    }
  }
})

// Spec 116 FR-003, FR-004, SC-002, SC-007: the brand roles of the default appearance are the layer's own
// values, and the primary is what the wordmark gradient starts from.
test('the default brand roles are the layer values and the gradient ends of the wordmark', () => {
  const expected: Record<Scheme, Record<string, string>> = {
    light: {
      primary: 'oklch(0.628 0.137 237)',
      secondary: 'oklch(0.62 0.21 322)',
      'secondary-foreground': 'oklch(0.145 0 0)',
      tertiary: 'oklch(0.84 0.17 90)',
      'tertiary-foreground': 'oklch(0.145 0 0)',
    },
    dark: {
      primary: 'oklch(0.7 0.153 237)',
      secondary: 'oklch(0.74 0.2 322)',
      'secondary-foreground': 'oklch(0.145 0 0)',
      tertiary: 'oklch(0.86 0.16 90)',
      'tertiary-foreground': 'oklch(0.145 0 0)',
    },
  }
  for (const scheme of ['light', 'dark'] as const) {
    const { tokens } = derive(DEFAULT_APPEARANCE, scheme)
    for (const [name, value] of Object.entries(expected[scheme])) {
      assert.equal(
        tokens[name as keyof typeof tokens],
        value,
        `${scheme} ${name}`,
      )
    }
  }
})

test('a brand role follows its own control and no other', () => {
  const base = derive(DEFAULT_APPEARANCE, 'light').tokens
  const changed = (control: 'primary' | 'secondary' | 'tertiary') =>
    derive({ ...DEFAULT_APPEARANCE, [control]: { preset: 'teal' } }, 'light')
      .tokens
  const differs = (a: typeof base, b: typeof base) =>
    TOKEN_NAMES.filter((name) => a[name] !== b[name])
  assert.deepEqual(differs(base, changed('secondary')), ['secondary'])
  assert.deepEqual(differs(base, changed('tertiary')), ['tertiary'])
  assert.deepEqual(
    differs(base, changed('primary')).sort(),
    ['primary', 'ring', 'sidebar-primary', 'sidebar-ring'].sort(),
  )
})

test('a readable custom secondary colour stays unchanged', () => {
  const { tokens, adjustments } = derive(
    { ...DEFAULT_APPEARANCE, secondary: { custom: '#ffffff' } },
    'dark',
  )
  assert.equal(tokens.secondary, 'oklch(1 0 0)')
  assert.deepEqual(
    adjustments.filter((adjustment) => adjustment.control === 'secondary'),
    [],
  )
})
