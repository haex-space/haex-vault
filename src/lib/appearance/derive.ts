// The CSS variables of an appearance for one colour scheme (spec 035-appearance-and-fields,
// contracts/token-map.md, research R4). Pure: the same function runs in the app and in
// `scripts/check-appearance*.ts`, which measures every pair of the token map for every colour field.
//
// Order: the tints give the surfaces and texts at the lightness the scheme has anyway; pairs that
// would be too faint lose chroma first, then the text moves in lightness; each brand role then looks
// for the lightness nearest to its own at which its label is readable (the primary also as a control
// against every surface; spec 116, research D4).
import {
  contrast,
  contrastRgb,
  solveLightness,
  CONTROL_MIN,
  TEXT_MIN,
} from './contrast.ts'
import {
  fitTint,
  formatOklch,
  mapToGamut,
  oklchToRgb,
  parseHex,
  rgbToOklch,
  type Oklch,
} from './oklch.ts'
import { BRAND_PRESETS, TINT_PRESETS } from './presets.ts'
import type { Appearance, ColorChoice, Control } from './schema.ts'
import {
  BRAND_START,
  CONTROL_PAIRS,
  DEFAULT_LIGHTNESS,
  SURFACES,
  TEXT_PAIRS,
  TOKEN_CONTROL,
  TOKEN_NAMES,
  isBrandControl,
  type BrandControl,
  type Scheme,
  type TintToken,
  type TokenName,
} from './tokens.ts'

export type AdjustmentReason = 'brand-contrast' | 'text-contrast'
export interface Adjustment {
  control: Control
  kind: 'lightness' | 'chroma'
  reason: AdjustmentReason
}
export interface Derived {
  tokens: Record<TokenName, string>
  adjustments: Adjustment[]
}

/** Highest chroma a tint may carry; more would turn a surface into a colour. */
const CHROMA_CAP = {
  window: 0.03,
  container: 0.03,
  component: 0.04,
  text: 0.04,
}

/** Chroma a tint keeps per unit of distance from white: light surfaces fade towards grey like
 * Tailwind's slate (50: L 0.984 / C 0.003, 300: L 0.869 / C 0.022), so they stay in gamut at their
 * own lightness instead of being pushed darker. */
const TAPER = 0.2

/** Safety margin over the limits, so rounding the values to three decimals cannot cross them. */
const MARGIN = 0.02

const WHITE: Oklch = { l: 0.985, c: 0, h: 0 }
const BLACK: Oklch = { l: 0.145, c: 0, h: 0 }

/** Resolves a tint's hue and capped chroma; an invalid choice falls back to a neutral tint. */
function tintOf(
  control: Exclude<Control, BrandControl>,
  choice: ColorChoice,
): { h: number; c: number } {
  const cap = CHROMA_CAP[control]
  if ('preset' in choice) {
    const preset =
      TINT_PRESETS.find((p) => p.id === choice.preset) ?? TINT_PRESETS[0]!
    return { h: preset.h, c: Math.min(preset.c, cap) }
  }
  const rgb = parseHex(choice.custom)
  if (!rgb) return { h: 0, c: 0 }
  const { h, c } = rgbToOklch(rgb)
  return { h, c: Math.min(c, cap) }
}

/** The colour a brand role starts from: a preset at the role's lightness for the scheme (and its own
 * dark chroma where it has one), a custom colour as it is, a teal fallback for an invalid choice. */
function brandStart(
  control: BrandControl,
  choice: ColorChoice,
  scheme: Scheme,
): Oklch {
  const l = BRAND_START[control][scheme]
  if ('preset' in choice) {
    const preset =
      BRAND_PRESETS.find((p) => p.id === choice.preset) ?? BRAND_PRESETS[0]!
    return {
      l,
      c: scheme === 'dark' ? (preset.cDark ?? preset.c) : preset.c,
      h: preset.h,
    }
  }
  const rgb = parseHex(choice.custom)
  return rgb ? rgbToOklch(rgb) : { l, c: 0.17, h: 180 }
}

/**
 * Derives CSS tokens for a resolved scheme without changing the stored appearance. Adjusts tints
 * and the lightness of the brand roles for contrast and returns adjustment notices alongside the token strings.
 */
export function derive(appearance: Appearance, scheme: Scheme): Derived {
  const adjustments: Adjustment[] = []
  const note = (adjustment: Adjustment) => {
    const known = adjustments.some(
      (a) => a.control === adjustment.control && a.kind === adjustment.kind,
    )
    if (!known) adjustments.push(adjustment)
  }

  const tints = {
    window: tintOf('window', appearance.window),
    container: tintOf('container', appearance.container),
    component: tintOf('component', appearance.component),
    text: tintOf('text', appearance.text),
  }
  const scale: Record<keyof typeof tints, number> = {
    window: 1,
    container: 1,
    component: 1,
    text: 1,
  }
  const shift: Partial<Record<TintToken, number>> = {}

  const tintColor = (name: TintToken): Oklch => {
    const control = TOKEN_CONTROL[name] as keyof typeof tints
    const tint = tints[control]
    const l = DEFAULT_LIGHTNESS[scheme][name] + (shift[name] ?? 0)
    return fitTint({
      l,
      c: Math.min(tint.c * scale[control], TAPER * (1 - l)),
      h: tint.h,
    })
  }
  const isTint = (name: TokenName): name is TintToken =>
    !isBrandControl(TOKEN_CONTROL[name])

  // Text pairs of tinted tokens: chroma first, then the lightness of the text.
  const textPairs = TEXT_PAIRS.filter(
    (pair): pair is readonly [TintToken, TintToken] =>
      isTint(pair[0]) && isTint(pair[1]),
  )
  for (let round = 0; round < 12; round += 1) {
    let changed = false
    for (const [fg, bg] of textPairs) {
      if (contrast(tintColor(fg), tintColor(bg)) >= TEXT_MIN + MARGIN) continue
      const controls = [
        ...new Set([TOKEN_CONTROL[fg], TOKEN_CONTROL[bg]]),
      ] as (keyof typeof tints)[]
      const reducible = controls.filter((control) => scale[control] > 0)
      if (reducible.length > 0) {
        for (const control of reducible) {
          scale[control] = Math.max(0, scale[control] - 0.25)
          note({ control, kind: 'chroma', reason: 'text-contrast' })
        }
      } else {
        shift[fg] = (shift[fg] ?? 0) + (scheme === 'light' ? -0.005 : 0.005)
        note({
          control: TOKEN_CONTROL[fg] as Control,
          kind: 'lightness',
          reason: 'text-contrast',
        })
      }
      changed = true
    }
    if (!changed) break
  }

  // The brand roles: the lightness nearest to the role's own at which a label on it is readable; the
  // primary is also a control (the ring, the active state), so it must stand out from every surface.
  const surfaceRgb = SURFACES.map((name) => oklchToRgb(tintColor(name)))
  const whiteRgb = oklchToRgb(WHITE)
  const blackRgb = oklchToRgb(BLACK)
  const brand = (control: BrandControl) => {
    const choice = appearance[control]
    const start = brandStart(control, choice, scheme)
    const meetsContrast = (candidate: Oklch) => {
      const rgb = oklchToRgb(candidate)
      return (
        Math.max(contrastRgb(rgb, whiteRgb), contrastRgb(rgb, blackRgb)) >=
          TEXT_MIN + MARGIN &&
        (control !== 'primary' ||
          surfaceRgb.every(
            (surface) => contrastRgb(rgb, surface) >= CONTROL_MIN + MARGIN,
          ))
      )
    }
    const solved = meetsContrast(start)
      ? start
      : solveLightness(start, meetsContrast)
    const color = mapToGamut(solved ?? start)
    const label =
      contrastRgb(oklchToRgb(color), whiteRgb) >= TEXT_MIN + MARGIN
        ? WHITE
        : BLACK
    if (
      'custom' in choice &&
      solved !== null &&
      Math.abs(solved.l - start.l) > 0.0015
    ) {
      note({ control, kind: 'lightness', reason: 'brand-contrast' })
    }
    return { color: formatOklch(color), label: formatOklch(label) }
  }

  const tokens = {} as Record<TokenName, string>
  for (const name of TOKEN_NAMES) {
    if (isTint(name)) tokens[name] = formatOklch(tintColor(name))
  }
  const primary = brand('primary')
  tokens.primary = primary.color
  tokens.ring = primary.color
  tokens['sidebar-primary'] = primary.color
  tokens['sidebar-ring'] = primary.color
  tokens['primary-foreground'] = primary.label
  tokens['sidebar-primary-foreground'] = primary.label
  for (const control of ['secondary', 'tertiary'] as const) {
    const { color, label } = brand(control)
    tokens[control] = color
    tokens[`${control}-foreground`] = label
  }
  return { tokens, adjustments }
}

export { CONTROL_PAIRS, TEXT_PAIRS }
