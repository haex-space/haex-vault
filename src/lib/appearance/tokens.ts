// The CSS variables the appearance settings set, which control sets which, and the pairs whose
// contrast is guaranteed (spec 035-appearance-and-fields, contracts/token-map.md). Pure.
import type { Control } from './schema.ts'

export type Scheme = 'light' | 'dark'

export const TOKEN_CONTROL = {
  primary: 'accent',
  'primary-foreground': 'accent',
  ring: 'accent',
  'sidebar-primary': 'accent',
  'sidebar-primary-foreground': 'accent',
  'sidebar-ring': 'accent',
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

/** Tokens the tints set; the accent tokens are derived from the surfaces instead. */
export type TintToken = {
  [Name in TokenName]: (typeof TOKEN_CONTROL)[Name] extends 'accent'
    ? never
    : Name
}[TokenName]
export const TINT_TOKENS = TOKEN_NAMES.filter(
  (name): name is TintToken => TOKEN_CONTROL[name] !== 'accent',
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
]

/** Control pairs (the control, the surface it sits on), at least 3:1. */
export const CONTROL_PAIRS: readonly (readonly [TokenName, TokenName])[] = (
  ['primary', 'ring'] as const
).flatMap((control) => SURFACES.map((surface) => [control, surface] as const))
