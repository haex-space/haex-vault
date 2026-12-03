// The colour token map the host puts into the context of every extension frame (spec 108). Pure.
// It is built from the values the appearance code already derived for the scheme on screen; it never
// derives itself, so a value in an extension is the value on haex-vault's own page.
import type { TokenName } from '../appearance/tokens.ts'

/**
 * The colour token names a host may send: the shared UI layer's list (spec 107, contracts/theme.md),
 * written without `--`. The brand roles `secondary` and `tertiary` are on it although the host
 * derives no value for them yet (their controls come with step 3).
 */
export const HOST_TOKEN_NAMES: readonly string[] = [
  'primary',
  'primary-foreground',
  'secondary',
  'secondary-foreground',
  'tertiary',
  'tertiary-foreground',
  'ring',
  'sidebar-primary',
  'sidebar-primary-foreground',
  'sidebar-ring',
  'background',
  'foreground',
  'card',
  'card-foreground',
  'popover',
  'popover-foreground',
  'muted',
  'muted-foreground',
  'hover',
  'hover-foreground',
  'border',
  'input',
  'sidebar',
  'sidebar-foreground',
  'sidebar-hover',
  'sidebar-hover-foreground',
  'sidebar-border',
]

/**
 * The appearance still names its neutral tokens the old way; the layer's names are the new ones.
 * Removed when holzi renames the tokens at the source (step 3 of the design system). The neutral
 * `secondary` and its foreground have no entry on purpose: in the layer `secondary` is a brand
 * role, so sending the neutral grey under that name would colour every brand-secondary element of
 * every extension grey. `muted` carries the neutral value.
 */
const RENAMED: Partial<Record<TokenName, string>> = {
  accent: 'hover',
  'accent-foreground': 'hover-foreground',
  'sidebar-accent': 'sidebar-hover',
  'sidebar-accent-foreground': 'sidebar-hover-foreground',
}

const NEUTRAL_SECONDARY: readonly TokenName[] = [
  'secondary',
  'secondary-foreground',
]

/** The map for `extension_host_context_set`: `{ '--name': value }`; `{}` without derived tokens. */
export function hostTokensOf(
  tokens: Readonly<Record<TokenName, string>> | null,
): Record<string, string> {
  if (!tokens) return {}
  const map: Record<string, string> = {}
  for (const [source, value] of Object.entries(tokens) as [
    TokenName,
    string,
  ][]) {
    if (NEUTRAL_SECONDARY.includes(source)) continue
    const name = RENAMED[source] ?? source
    if (HOST_TOKEN_NAMES.includes(name)) map[`--${name}`] = value
  }
  return map
}
