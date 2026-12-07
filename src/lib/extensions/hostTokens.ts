// The colour token map the host puts into the context of every extension frame (spec 108). Pure.
// It is built from the values the appearance code already derived for the scheme on screen; it never
// derives itself, so a value in an extension is the value on haex-vault's own page.
import type { TokenName } from '../appearance/tokens.ts'

/**
 * The colour token names a host may send: the shared UI layer's list (spec 107, contracts/theme.md),
 * written without `--`. The brand roles `secondary` and `tertiary` are on it although the host
 * derives no value for them yet (their controls come with step 3b); the appearance names its tokens the
 * way the layer does (spec 115), so nothing is renamed on the way out.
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

/** The map for `extension_host_context_set`: `{ '--name': value }`; `{}` without derived tokens. */
export function hostTokensOf(
  tokens: Readonly<Record<TokenName, string>> | null,
): Record<string, string> {
  if (!tokens) return {}
  const map: Record<string, string> = {}
  for (const [name, value] of Object.entries(tokens) as [TokenName, string][]) {
    if (HOST_TOKEN_NAMES.includes(name)) map[`--${name}`] = value
  }
  return map
}
