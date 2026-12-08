# Research: The appearance gets the brand colours secondary and tertiary

Decisions taken while planning. Numbers were measured in the working tree on 2026-12-08.

## D1. Version 2 for the stored value and the file; version 1 still read

**Decision**: `serializeAppearance` and `exportFile` write `v: 2` with the seven controls (`primary`, `secondary`,
`tertiary`, `window`, `container`, `component`, `text`) and `windowHint`. `parseAppearance` and `parseAppearanceFile` read
version 1 too: its `accent` becomes `primary`, `secondary` and `tertiary` get their defaults. A file has an outer and an
inner `v`; both must be the same version, else the reason is `version`. Unknown versions keep today's handling
(file: refused with `version`; stored value: default). If a stored value holds both `accent` and `primary`, `primary`
wins.

**Rationale**: The operator chose it (Clarifications). The version says which shape is in front of the reader, the strict
all-or-nothing import stays strict (a version 1 file must have exactly the old fields, a version 2 file exactly the new),
and nothing is "repaired".

**Alternatives**: keep `v: 1` and read both shapes (the number would mean two things); refuse version 1 files (loses the
primary colour of every old export).

## D2. Presets for the brand roles

**Decision**: One list for all three brand controls: the old accent presets plus `fuchsia` (h 322, c 0.21) and `gold`
(h 90, c 0.17), placed after `pink` and after `yellow`. `ACCENT_PRESETS` is renamed `BRAND_PRESETS`. The row sample colour
is taken at one middle lightness (`oklch(0.65 c h)`) for all three, so `gold` and `yellow` look close in a swatch; the
labels tell them apart.

**Rationale**: `yellow` is hue 95 at chroma 0.17; the layer's gold is hue 90 and must be reproduced exactly (FR-004), and
changing `yellow` would change what people who chose it see. Separate lists per role were not asked for (spec assumption).

**Alternatives**: move `yellow` to hue 90 (changes an existing choice); a separate preset list per role (more code, no
requirement).

## D3. The defaults equal the layer's, by a start table and a dark chroma

**Measured**: the layer's `theme.css` holds secondary `oklch(0.62 0.21 322)` (light) and `oklch(0.74 0.2 322)` (dark),
tertiary `oklch(0.84 0.17 90)` and `oklch(0.86 0.16 90)`, both with the foreground `oklch(0.145 0 0)`. All four are inside
the sRGB gamut as given (mapping them to the gamut changes nothing), so equality needs the exact lightness and chroma. The
dark chroma is 0.01 below the light one in both roles, so one chroma per preset cannot give both.

**Decision**: a table of start lightness per role and scheme (`secondary`: 0.62 light, 0.74 dark; `tertiary`: 0.84, 0.86;
`primary` keeps 0.65 and 0.7), and an optional `cDark` on a preset (`fuchsia` 0.2, `gold` 0.16), used in the dark scheme
when present. The text colour is `oklch(0.145 0 0)` because the existing rule takes white only when it reaches 4.5:1
(measured: black on the four values reaches 4.88, 7.85, 12.06 and 12.88).

**Rationale**: It reproduces the layer without touching it, and the test "derive of the default equals the layer's theme"
(already in `check-appearance.ts`) extends to the four new tokens, so a change of the layer's defaults is caught.

**Alternatives**: ask the layer to use one chroma (a change in another repository and a new release for 0.01);
accept a difference of 0.01 in chroma (breaks SC-002's "zero differences" for no gain).

## D4. What "readable" means for a brand role

**Decision**: `primary` keeps both criteria (its label at 4.5:1 and the colour as a control at 3:1 against every surface).
`secondary` and `tertiary` use the label criterion only: they colour badges, chips and gradient ends, not controls against
a surface, and the layer's own gold (lightness 0.84 on a white card, about 1.5:1) would fail the 3:1 test. For a custom
colour the search starts at its own lightness and moves to the nearest value that passes, as for the primary; the page
notes "adjusted" with the reason `brand-contrast` (formerly `accent-contrast`).

**Alternatives**: the control criterion for all three (the default gold would be adjusted away from the layer's value).

## D5. A guard for old class names that does not depend on the migration flag

**Measured**: with the flag on, the layer's `old-neutral` rule reports `to-secondary` in the wordmark gradient
(`src/pages/index.vue:195`), so the brand role cannot be used while the flag is on.

**Decision**: the flag goes off; `scripts/check-old-neutral-names.ts` reports `bg-accent`, `text-accent-foreground` and
`sidebar-accent` (with the other utility prefixes, `/opacity`, variants such as `hover:` and `dark:`, and `var(--accent)` /
`var(--sidebar-accent)`) in `src/**/*.{vue,ts,css}`; it is a `node --test` file (unit cases for the matcher and a scan that
must find nothing), run after the layer's check by `pnpm check:design`. The brand `secondary` and `tertiary` are never
matched.

**Alternatives**: keep the flag on with an exception for the gradient (hides future real misuse of `secondary`); an ESLint
rule (lint does not parse class strings); do nothing (a stray `bg-accent` paints nothing and nobody says so).

## D6. The wordmark gradient from the roles

**Measured**: the host-only variables are light `oklch(0.628 0.137 237)` to `oklch(0.62 0.21 322)` and dark
`oklch(0.72 0.16 237)` to `oklch(0.74 0.2 322)`. The derived light primary equals the light start; the derived dark primary
is `oklch(0.7 0.153 237)`, not 0.72/0.16. Both ends of the light gradient and the dark end equal `primary` and `secondary`.

**Decision**: `from-primary to-secondary`; the two variables and their `@theme` lines are removed. The dark start shifts by
0.02 in lightness; this is the change the design accepts by replacing the variables (spec FR-010, SC-007 say so).

**Alternatives**: keep the variables as a copy of the roles (a second source for the same colour, which the design removes).

## D7. The action catalog and old callers

**Decision**: `settings.appearance.set` takes `primary`, `secondary`, `tertiary`, `window`, `container`, `text`,
`component`, `windowHint`; descriptions and the preset list in `COLOR_CHOICE` are updated. `setAsync` throws for a key that
is not a control or `windowHint` (message names the key and, for `accent`, says `primary`). No alias is kept (design
decision 10).

**Rationale**: today an unknown key is skipped without a word, so an agent that still sends `accent` would think it
succeeded.

## D8. Test data

**Decision**: the version 1 cases use literals written in the test (a stored value and a file as the build before this
change wrote them), the same way spec 115 did for the neutral values; the rig compares painted values against a baseline
taken from a debug build of `main` before the change.
