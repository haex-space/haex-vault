# Research: One design system for haex-vault and the haextensions (the UI layer)

Findings of 2026-12-03. "Verified" means run or read in this session; everything else is a decision.

## R1: How does one shared check reach two repositories?

**Decision**: The check is a script of the layer (`packages/haex-ui/scripts/check-design.js`). A consuming repository
installs the layer as a dev dependency pinned by the full commit SHA of the haextension repository and a sub-path:
`"@haex-space/ui": "github:haex-space/haextension#<sha>&path:/packages/haex-ui"`. The script then sits at
`node_modules/@haex-space/ui/scripts/check-design.js`, and the repository's `package.json` runs it as
`"check:design": "node node_modules/@haex-space/ui/scripts/check-design.js"`.

**Corrected in stage C**: Node refuses to strip types of files under `node_modules` (`ERR_UNSUPPORTED_NODE_MODULES_TYPE_STRIPPING`), so the script and the modules it imports are plain JavaScript with JSDoc (`.js`), not TypeScript; the colour-name list moved to `lib/colour-names.js` because the check and `lib/tokens.ts` both read it. Proven in an empty project with a commit of the stage C branch.

**Verified**: in an empty project `pnpm add -D "github:haex-space/haextension#b46f67d8…&path:/packages/haex-ui"`
installed `@haex-space/ui 0.2.0` with `assets`, `components`, `lib`, … at that path. The shorter form with a
`codeload` tarball URL and `#path:` installed the whole repository's root package instead, so the form above is the one
to use.

**Rationale**: One implementation, no copy to drift, a stable path, pinned by an immutable revision (constitution IV).
The Nuxt `extends` of holzi names the same commit; both pins move together.

**Alternatives considered**:

- _The npm package `@haex-space/ui`_: the registry has 0.1.0 only, while the layer is 0.2.0; publishing is not part
  of how holzi consumes it. Rejected.
- _The c12 cache of Nuxt's `extends`_ (`node_modules/.c12/github_haex_space_<hash>`): the directory name is a hash and
  holzi has several, one per past pin. Rejected.
- _A copy of the script per repository_: two implementations drift. Rejected.
- _A package of its own_: another package to release for a script of a few hundred lines. Rejected for now; the script's
  CLI is the interface, so it can move out later without changing the consumers.

**Note**: installing the layer pulls its peer dependencies. holzi and haextension already have them, so no new package
arrives in practice; the dev dependency adds only the layer's own files. To check when step 3 lands.

## R2: Test runner for the layer

**Decision**: `node --test` on TypeScript files, as holzi's `check:*` scripts (`node --test scripts/check-….ts`). Node
in this environment is 26.10; holzi requires a Node that strips types (22.19+).

**Rationale**: The layer has no test runner today, and the check and the token functions are pure. No new dev
dependency, and the layer's tests look like holzi's.

**Alternatives considered**: Vitest (the apps use it; the layer would need its own config and dependency for a few
pure functions). Rejected.

## R3: How does the check find colours?

**Decision**: Line-based regular expressions over the repository's source files, no parser.

- _Colour literal_: `#` followed by 3, 4, 6 or 8 hex digits at a word boundary, and the functions `rgb(`, `rgba(`,
  `hsl(`, `hsla(`, `hwb(`, `lab(`, `lch(`, `oklab(`, `oklch(`, `color(`, `color-mix(` with a literal argument.
- _Palette class_: a colour utility prefix (`bg`, `text`, `border`, `ring`, `from`, `via`, `to`, `fill`, `stroke`,
  `outline`, `decoration`, `divide`, `shadow`, `caret`, `accent`) followed by a Tailwind palette name (`slate` … `rose`)
  and a step (`50` … `950`), with any variant prefix. `black`, `white`, `transparent` and `current` are not flagged:
  scrims and pure black or white are not brand colours.
- _Arbitrary colour value_: a utility with `[...]` whose content is a colour literal or a CSS colour name.
- Skipped: the theme file, files the config lists, `url(#id)` and `href="#…"`, and generated or vendored directories
  (listed by the files rule, R4).

**Rationale**: The set of sources is `.vue`, `.ts`, `.css`, `.html`; a parser for each is heavy, and the rules are
about surface text. A false positive (a hex-looking anchor) is handled by the exception list with a reason, which is
the intended way.

**Alternatives considered**: PostCSS plus a Vue template compiler (accurate, but an order of magnitude more code and
dependencies for the same findings). Rejected.

## R4: Which files does the check read?

**Decision**: `git ls-files --cached --others --exclude-standard` (a new file is checked before it is committed), filtered by the extensions of R3, the config's `include` and never `node_modules`. Paths in the config are relative to the directory of the config file, so the layer's own run and a run from the repository root follow the same rule.

**Rationale**: It follows `.gitignore` exactly, so build output (`.output`, `.nuxt`, `dist`, `node_modules`) is out
without a list; it is fast. A repository that is not a git checkout is out of scope for the check and the script says
so (exit code 2).

**Alternatives considered**: A directory walk with a hard-coded ignore list (would drift from `.gitignore`).
Rejected.

## R5: How are the old neutral names found while a repository migrates?

**Decision**: With `"migration": true` in the config the check reports every use of `secondary` and `accent` as a
utility (`bg-`, `text-`, `border-`, `ring-`, `from-`, `to-`, `fill-`, `stroke-`, with variants, with the `-foreground`
suffix, and as `sidebar-accent`) and as a variable (`var(--secondary)`, `var(--accent)`, `--sidebar-accent`). The
finding says "decide: neutral (use `muted` / `hover`) or brand (keep `secondary`)".

**Rationale**: `secondary` keeps its name with a new meaning, so by name alone an old neutral use cannot be told from
a new brand use. Listing every use once is the only exact way; after the migration the repository sets `migration` to
false and the rule is silent (a new brand use is then legal). The layer's own config has the mode on in stage A and off
when the layer's 26 component files are converted.

**Alternatives considered**: Detecting by context (hover, chip, selected) with heuristics: wrong both ways. Rejected.
Renaming the old neutral to a throw-away name first and back: two passes over a hundred files. Rejected.

## R6: How does the plugin get the map?

**Decision**: The plugin reads `useNuxtApp().$haexVault` when it exists (the SDK's Nuxt plugin, which every extension
loads, typed in `vault-sdk/src/runtime/nuxt.types.d.ts`), and watches `$haexVault.state.value.context`. It uses the
context's `tokens` field (added in step 2) as a flat `Record<string, string>`. The access is duck-typed, so the layer
takes no dependency on the SDK, and an extension without the SDK, or an older host without `tokens`, leaves the plugin
idle.

**Verified**: haex-notes reads the same state in `app/stores/haexvault.ts`
(`watch(() => haexVault.state.value.context, …)`) for `theme` and `locale`; the SDK fires
`haextension:context:changed` (`vault-sdk/src/events.ts`) and the host reports only `theme` and `locale` today
(`holzi/src/composables/useExtensionHost.ts`).

**Behaviour** (contract `token-map.md`): known names only; a value must be a CSS colour as the plugin's validator
accepts it; the previous map's names are removed from `<html>` when the new map lacks them; the plugin sets variables
on `document.documentElement.style` and touches nothing else.

**Rationale**: It is the path the colour scheme already takes; no second channel. The layer stays usable without the SDK.

**Alternatives considered**: The SDK applies the tokens itself (rejected by the operator: the SDK only delivers
data). An event of its own (a second channel for the same data). Rejected.

**Limit**: for a user with a changed appearance the first paint shows the defaults until the context arrives; the
default appearance has no jump (FR-012). That is a property of the context's arrival, not of the plugin.

## R7: The default values

**Decision**: Primary: Sky as holzi's `--primary` (light `oklch(0.628 0.137 237)`, dark `oklch(0.7 0.153 237)`).
Secondary: Fuchsia as holzi's `--brand-to` (`oklch(0.62 0.21 322)`), the dark step chosen as the primary's is.
Tertiary: gold, `oklch(0.84 0.17 90)` light and `oklch(0.86 0.16 90)` dark (decided in stage A, below).

**Settled in stage A** (haex-space/haextension#194): holzi's `--warning` is `oklch(0.745 0.15 74.304)`. The Tailwind
amber step (`oklch(0.769 0.188 70.08)`) is 0.047 from it in OKLab, i.e. the two read as one colour, so the tertiary moved
toward gold: `oklch(0.84 0.17 90)` is 0.106 from the light `warning`, and the dark pair is 0.2 apart. A test pins a
distance of at least 0.1 in both schemes, so the choice is not by eye. The contrast of each `-foreground` is at least
4.5:1 in both schemes (tested); white on Sky (3.3:1) and on Fuchsia (3.9:1) does not reach it, so all three roles use the
dark text colour. The use of the two roles stays apart by the rules of the `DESIGN.md`.

**Rationale**: Re-using the existing values keeps the haex-vault look; only the tertiary is new.

## R8: Where does the compact mode live, and does it keep winning?

**Decision**: In `theme.css`, as the same unlayered `@media (max-width: 767px)` rules holzi has in `tailwind.css`
(type steps through `:root` variables, a least height for plain buttons, the sizes of the layer's controls through
`[data-slot=…]` selectors, menu and list entries). The opt-out class is `haex-dense` (holzi's name today).

**Verified**: In holzi the rules are unlayered, which is why they win over the layer's utility classes; the layer's
`theme.css` is imported by the app's CSS after `@import 'tailwindcss'`, so they stay unlayered there too.

**Rationale**: They depend on the layer's own markup (`data-slot`, the `h-9` family), so they belong with the layer.

**Outcome of the split (T006)**:

| holzi `tailwind.css`                                                                                                                                                         | Moved to the layer?                                                                                                                                    |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--spacing`, type steps as `:root` variables, least height of plain buttons, `[data-slot=button\|input\|input-group\|textarea]` sizes, menu and list entries and their icons | Yes (compact mode)                                                                                                                                     |
| `.chat-markdown` and its monospace stack                                                                                                                                     | No, holzi's own content                                                                                                                                |
| `haex-safe-area`, `haex-keyboard-room`, the drawer rules                                                                                                                     | No, they read holzi's `--haex-inset-*` from its own plugin                                                                                             |
| the dialog scrollbar gap `[role='dialog'] > …`                                                                                                                               | No (the plan keeps it in holzi)                                                                                                                        |
| the empty `[data-slot='input'], … { }` rule                                                                                                                                  | Dead, not copied                                                                                                                                       |
| one background for fields (`--background` on `input`, `input-group`, `textarea`, `floating-label`, combobox trigger); `min-width: 0` for `:has(> [data-slot='input-group'])` | **Open**: they style the layer's controls but are outside this spec's scope list; moving them changes how fields look in extensions. Decide in step 3. |

**Risk**: holzi also has rules for its own elements (`.chat-markdown`, the dialog scrollbar gap, `button:not([data-slot])`);
those that style the layer's controls move, those that style holzi's own components stay in holzi. Stage A lists
which is which in its task.

## R9: Parity of the token lists and the theme

**Decision**: `theme.test.ts` reads `theme.css` and checks that (a) every name in `HOST_TOKEN_NAMES` is declared in
`:root` and `.dark`, (b) every colour variable declared there is in `HOST_TOKEN_NAMES` or in `FIXED_TOKEN_NAMES`, (c)
the two lists do not overlap, (d) every colour token has its `--color-*` mapping in `@theme inline`. The same function is
exported (`checkTokenParity`) so that holzi's step 3 can test its own list against the layer's.

**Rationale**: The host's list and the theme are in two repositories; a name on one side only is silent otherwise.

**Alternatives considered**: Generating the list from the CSS at build time (one more build step in a layer that has
none). Rejected; the test is enough.
