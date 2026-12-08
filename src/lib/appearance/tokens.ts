// The CSS variables the appearance settings set, which control sets which, and the pairs whose
// contrast is guaranteed (spec 035-appearance-and-fields, contracts/token-map.md). Pure.
import type { Control } from './schema.ts'

export type Scheme = 'light' | 'dark'

export const TOKEN_CONTROL = {
  primary: 'primary',
  'primary-foreground': 'primary',
  ring: 'primary',
  'sidebar-primary': 'primary',
  'sidebar-primary-foreground': 'primary',
  'sidebar-ring': 'primary',
  secondary: 'secondary',
  'secondary-foreground': 'secondary',
  tertiary: 'tertiary',
  'tertiary-foreground': 'tertiary',
  background: 'window',
  card: 'container',
  popover: 'container',
  sidebar: 'container',
  muted: 'component',
  hover: 'component',
  input: 'component',
  border: 'component',
  'sidebar-hover': 'component',
  'sidebar-border': 'component',
  foreground: 'text',
  'card-foreground': 'text',
  'popover-foreground': 'text',
  'hover-foreground': 'text',
  'sidebar-foreground': 'text',
  'sidebar-hover-foreground': 'text',
  'muted-foreground': 'text',
} as const satisfies Record<string, Control>

export type TokenName = keyof typeof TOKEN_CONTROL
export const TOKEN_NAMES = Object.keys(TOKEN_CONTROL) as TokenName[]

/** The name of the CSS variable of a token. */
export const cssVar = (name: TokenName) => `--${name}`

/** The three brand roles: the colours the person chooses, each derived with a readable text colour. */
export const BRAND_CONTROLS = ['primary', 'secondary', 'tertiary'] as const
export type BrandControl = (typeof BRAND_CONTROLS)[number]
export const isBrandControl = (control: string): control is BrandControl =>
  (BRAND_CONTROLS as readonly string[]).includes(control)

/** Lightness a brand role starts from per scheme: the primary's own, and the layer's defaults for the
 * secondary and the tertiary (spec 116, research D3). */
export const BRAND_START: Record<BrandControl, Record<Scheme, number>> = {
  primary: { light: 0.65, dark: 0.7 },
  secondary: { light: 0.62, dark: 0.74 },
  tertiary: { light: 0.84, dark: 0.86 },
}

/** Tokens the tints set; the brand tokens are derived from the surfaces instead. */
export type TintToken = {
  [Name in TokenName]: (typeof TOKEN_CONTROL)[Name] extends BrandControl
    ? never
    : Name
}[TokenName]
export const TINT_TOKENS = TOKEN_NAMES.filter(
  (name): name is TintToken => !isBrandControl(TOKEN_CONTROL[name]),
)

/** Lightness of each tinted token without a tint (the grey defaults of the UI layer's theme). */
export const DEFAULT_LIGHTNESS: Record<Scheme, Record<TintToken, number>> = {
  light: {
    background: 0.955,
    card: 0.99,
    popover: 0.99,
    sidebar: 0.955,
    muted: 0.97,
    hover: 0.97,
    input: 0.922,
    border: 0.922,
    'sidebar-hover': 0.97,
    'sidebar-border': 0.922,
    foreground: 0.145,
    'card-foreground': 0.145,
    'popover-foreground': 0.145,
    'hover-foreground': 0.205,
    'sidebar-foreground': 0.145,
    'sidebar-hover-foreground': 0.205,
    // 0.556 reaches only 4.15:1 against the background; 4.5:1 is the limit (research R4).
    'muted-foreground': 0.53,
  },
  dark: {
    background: 0.205,
    card: 0.205,
    popover: 0.205,
    sidebar: 0.205,
    muted: 0.269,
    hover: 0.269,
    input: 0.35,
    border: 0.269,
    'sidebar-hover': 0.35,
    'sidebar-border': 0.269,
    foreground: 0.985,
    'card-foreground': 0.985,
    'popover-foreground': 0.985,
    'hover-foreground': 0.985,
    'sidebar-foreground': 0.985,
    'sidebar-hover-foreground': 0.985,
    'muted-foreground': 0.708,
  },
}

/** Surfaces a control can sit on; text and controls are measured against each. */
export const SURFACES = [
  'background',
  'card',
  'popover',
  'sidebar',
  'muted',
] as const

/** Text pairs (foreground, background), at least 4.5:1. */
export const TEXT_PAIRS: readonly (readonly [TokenName, TokenName])[] = [
  ['foreground', 'background'],
  ['foreground', 'card'],
  ['foreground', 'popover'],
  ['foreground', 'sidebar'],
  ['foreground', 'muted'],
  ['foreground', 'hover'],
  ['card-foreground', 'card'],
  ['popover-foreground', 'popover'],
  ['sidebar-foreground', 'sidebar'],
  ['hover-foreground', 'hover'],
  ['muted-foreground', 'background'],
  ['muted-foreground', 'card'],
  ['muted-foreground', 'muted'],
  ['primary-foreground', 'primary'],
  ['secondary-foreground', 'secondary'],
  ['tertiary-foreground', 'tertiary'],
]

/** Control pairs (the control, the surface it sits on), at least 3:1. */
export const CONTROL_PAIRS: readonly (readonly [TokenName, TokenName])[] = (
  ['primary', 'ring'] as const
).flatMap((control) => SURFACES.map((surface) => [control, surface] as const))
