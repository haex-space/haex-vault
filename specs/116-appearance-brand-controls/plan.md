# Implementation Plan: The appearance gets the brand colours secondary and tertiary

**Branch**: `feat/appearance-seven-controls` | **Date**: 2026-12-08 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/116-appearance-brand-controls/spec.md`

## Summary

The appearance model grows from five controls to seven: the control called `accent` becomes `primary`, and `secondary`
and `tertiary` are new. Each brand control derives its role colour and a readable text colour for the scheme on screen;
the defaults are the layer's own (Fuchsia, gold), reached by a small per-role start table and two new presets. The
stored appearance and the appearance file move to version 2 and still read version 1 (`accent` becomes `primary`). The
settings page shows three brand rows, the extension map carries the four new tokens without a change of its name list,
the wordmark gradient runs from `primary` to `secondary` and its two host-only variables go. The design check runs with
the migration flag off, and a small host check keeps the three old neutral class names out of `src/`, run by the same
`pnpm check:design`.

## Technical Context

**Language/Version**: TypeScript 5 / Vue 3 / Nuxt 4.7 (static, `ssr: false`), Tailwind CSS 4, Node 22.19 for scripts

**Primary Dependencies**: `@haex-space/ui` `^0.3.1` (already locked; its `theme.css` already holds `--secondary`,
`--tertiary` and their `@theme` mappings), no new dependency

**Storage**: The vault preference `appearance.theme` (JSON text, synced vault data). Version 1 (five controls, key
`accent`) is read, version 2 is written. No migration job; an old value is rewritten on the next save.

**Testing**: `node --test` check scripts (`check-appearance.ts`, `check-appearance-file.ts`,
`check-appearance-matrix.ts`, `check-extensions-host-tokens.ts`, a new `check-old-neutral-names.ts`), the layer's design
check, the end to end rig (`appearance-basic`, `appearance-sync-two-devices`, `extension-context-tokens`,
`neutral-tokens-equal`)

**Target Platform**: Desktop and Android; front end and tooling only, no Rust change

**Project Type**: Desktop and mobile app (Nuxt front end, Tauri shell)

**Performance Goals**: A change of a brand colour is visible in the page and in an open extension frame within one
second (SC-004); `derive()` runs the same as today with two more roles (a lightness search each)

**Constraints**: No change of any other painted token (SC-001); the default brand roles equal the layer's values
(SC-002); no machine-local path in committed configuration (constitution II); no new colour literal or palette class
(FR-012)

**Scale/Scope**: 5 library files, 4 settings components, 2 locale files, 1 stylesheet, 1 page, 4 check scripts and 4 rig
files change; 1 new check script; `derive.ts` is 211 lines and stays well below 500

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

| Principle                                         | Result                                                                                                      |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                              | Pass. Colours only.                                                                                         |
| II. No local absolute paths                       | Pass. The check scans `src/` by repository-relative glob.                                                   |
| III. Project identity is device-independent       | Pass. The appearance is vault data, synced like today; nothing is bound to a device.                        |
| IV. Cross-repo references pin immutable revisions | Pass. No new reference; the layer stays at the locked version.                                              |
| V. External sources opt-in                        | Pass. No new source.                                                                                        |
| VI. Self-modifying instructions review-gated      | Pass. The check change is a reviewable diff.                                                                |
| VII. Relay unavailability never blocks local work | Pass. Nothing here touches the network.                                                                     |
| VIII. No concealment instructions                 | Pass. The action description tells agents the new names; nothing is hidden.                                 |
| Workflow: no squash-merge, Conventional Commits   | Applies to landing: rebase-merge, commit messages in Conventional Commits, no attribution lines (operator). |

Re-check after design: unchanged. No violations, nothing to justify.

## Reuse

Result of `speckit.reuse.plan`. Every "Extended" change comes before the code that depends on it (tasks follow this
order).

**Reused as it is**

- The OKLCH maths and the lightness search: `solveLightness`, `contrast`, `contrastRgb`, `TEXT_MIN`, `MARGIN` in
  `src/lib/appearance/contrast.ts` and `derive.ts`; `mapToGamut`, `formatOklch`, `parseHex`, `rgbToOklch` in
  `src/lib/appearance/oklch.ts`.
- `validChoice`, `parseColorScheme`, the all-or-nothing file reading skeleton in `parseAppearanceFile`
  (`schema.ts:140` ff.).
- `SettingsAppearanceColorRow` (`src/components/settings/AppearanceColorRow.vue`), `SettingsColorSwatches`,
  `SettingsRow`, `SettingsGroup`: one row per control, unchanged in behaviour.
- `useAppearance` apply loop over `TOKEN_NAMES` (`useAppearance.ts:65`): new tokens are applied by being in the list.
- `hostTokensOf` and `HOST_TOKEN_NAMES` (`src/lib/extensions/hostTokens.ts`): the names `secondary`, `tertiary` and their
  foregrounds are already on the list; a derived value now reaches them with no code change.
- The layer's `theme.css` (`@theme` mappings `--color-secondary`, `--color-tertiary`): no stylesheet mapping is added.
- The layer's `check-design.js` and `design-check.config.json` (`migration` set to `false`, the colour-rule exception
  stays).
- The rig scenarios `neutral-tokens-equal` (baseline comparison), `appearance-basic`, `appearance-sync-two-devices`,
  `extension-context-tokens`.

**Extended**

- `src/lib/appearance/presets.ts`: `ACCENT_PRESETS` becomes `BRAND_PRESETS` and gains `fuchsia` (h 322, c 0.21) and
  `gold` (h 90, c 0.17), each with an optional `cDark` (0.2, 0.16) so the dark default equals the layer's; callers:
  `schema.ts` (`presetsFor`), `derive.ts` (start colour), `ColorSwatches.vue`, `check-appearance*.ts`.
- `src/lib/appearance/tokens.ts`: `TOKEN_CONTROL` renames the control `accent` to `primary` and gains `secondary`,
  `secondary-foreground`, `tertiary`, `tertiary-foreground`; `TEXT_PAIRS` gains the two foreground pairs; `TintToken`
  excludes every brand control, not only the accent; callers: `derive.ts`, `useAppearance.ts`, `hostTokens.ts`, the
  check scripts.
- `src/lib/appearance/schema.ts`: `CONTROLS` (7), `Appearance`, `DEFAULT_APPEARANCE`, `presetsFor`, `parseAppearance`,
  `serializeAppearance`, `parseAppearanceFile`, `exportFile` (version 2, version 1 still read); callers:
  `useAppearance.ts`, `settingsActions.ts`, `settingsActionHandlers.ts`, `AppearanceColorRow.vue`, `ColorSwatches.vue`,
  the check scripts.
- `src/lib/appearance/derive.ts`: the accent block becomes one function for a brand role (start lightness per role and
  scheme, text-contrast criterion for `secondary` and `tertiary`, the existing text-and-control criterion for
  `primary`); `Adjustment.control` and the reason `accent-contrast` become `brand-contrast` (locale key follows).
- `src/composables/useAppearance.ts`: `setAsync` rejects a patch key that is not a control (an `accent` from an old
  caller must fail loudly, not be ignored).
- `src/lib/actions/settingsActions.ts` (`APPEARANCE_PROPERTIES`, descriptions, `COLOR_CHOICE` text),
  `src/lib/settings/registry.ts` (`settingKeys`), `src/components/settings/AppearanceView.vue` (three brand rows),
  `ColorSwatches.vue` (`swatchColor` for every brand control), `AppearanceWindowHint.vue` label text, `de.json` and
  `en.json` (names, presets, reasons).
- `src/pages/index.vue` and `src/assets/css/tailwind.css`: the gradient uses `from-primary to-secondary`; the
  `--brand-from`/`--brand-to` variables and their `@theme` lines are removed.
- `package.json`: `check:design` runs the layer's check and then the new host check.

**New**

- `scripts/check-old-neutral-names.ts`: a `node --test` file with the matcher for the three old class names (and their
  variant, opacity and `var(--…)` forms) and a scan of `src/` that must find none. Candidates looked at: the layer's
  `old-neutral` rule (only runs in migration mode, and also flags the brand `to-secondary`, so it cannot stay on) and
  an ESLint rule (the repository's lint does not parse class strings). Lives next to the other `check-*.ts`; the matcher
  itself is `scripts/old-neutral-names.ts` (the repository's `inline-tests` rule keeps tests out of non-test files).
- The probe for the default brand colours is a test case inside `check-appearance.ts`, not a new file.

## UI Building Blocks

Result of `speckit.design.plan`. `DESIGN.md` exists and was read (sections 2, 4, 6, 7).

**Reused as it is**

- `SettingsGroup` and `SettingsRow` (settings page layout), `SettingsAppearanceColorRow` and `SettingsColorSwatches`
  (the row with preset fields, a custom colour popover, the "adjusted" note): the three brand rows are three uses of the
  same row as the four existing ones.
- Feedback follows `DESIGN.md` section 6: a failed save is a toast through `failed`, success is silent, the row shows the
  adjusted note below.

**Extended**

- `SettingsColorSwatches`: the sample colour of a field for the three brand controls (a sample of the role at a fixed
  middle lightness), not only for the accent. No new variant, one condition changes from `=== 'accent'`.
- `DESIGN.md` section 2: the role row is already updated by spec 115; this spec adds one line that the three brand roles
  are the three user-chosen colours and the wordmark gradient is `primary` to `secondary`.

**New**

- Nothing. No new component, no page-local variant. The two new presets (`fuchsia`, `gold`) are names in the locale
  files, not building blocks.

No conflict with `DESIGN.md`: it neither forbids nor leaves open a further colour row.

## Project Structure

### Documentation (this feature)

```text
specs/116-appearance-brand-controls/
├── spec.md
├── plan.md              # this file
├── research.md          # decisions D1 to D8
├── data-model.md        # appearance v2, brand roles, token control map
├── quickstart.md        # how to verify
├── contracts/
│   ├── appearance-v2.md # stored value and file, versions 1 and 2
│   ├── token-map.md     # the tokens the controls drive, the map for extensions
│   └── old-names-check.md
└── checklists/requirements.md
```

### Source Code (repository root)

```text
src/lib/appearance/        presets.ts, tokens.ts, schema.ts, derive.ts
src/composables/           useAppearance.ts
src/components/settings/   AppearanceView.vue, ColorSwatches.vue, AppearanceWindowHint.vue
src/lib/actions/           settingsActions.ts
src/lib/settings/          registry.ts
src/i18n/locales/          de.json, en.json
src/pages/index.vue        gradient
src/assets/css/            tailwind.css
scripts/                   check-appearance.ts, check-appearance-file.ts, check-appearance-matrix.ts,
                           check-extensions-host-tokens.ts, check-old-neutral-names.ts (new)
scripts/e2e/               scenarios and lib/appearance.ts
design-check.config.json, package.json, DESIGN.md
```

**Structure Decision**: No new folder. The model change stays in the existing pure appearance library, tested by the
existing check scripts; the one new file is the host's old-name check beside the other `check-*.ts`.

## Phases

1. **Measure**: from a debug build of `main` (which has spec 115), capture the painted tokens (the baseline of
   `neutral-tokens-equal`), light and dark, default and tinted; record the layer's default brand values.
2. **Model** (pure, test first): presets, token map, `derive()` for the brand roles, schema version 2 with the version 1
   reading, `setAsync` guard. `check:appearance*` green.
3. **Surface**: settings rows, labels in both languages, registry, action catalog text, window hint label.
4. **Extensions and look**: the map test grows by four entries; gradient to `primary`/`secondary`, host-only variables
   removed.
5. **Guard**: the old-names check, `check:design` runs both, the migration flag off.
6. **Verify**: rig scenarios against the baseline (every non-brand token equal; brand tokens equal the layer's defaults),
   the version 1 stored and file cases, `lint`, `typecheck`, `typecheck:scripts`, full CI by `workflow_dispatch`.
7. **Land**: pull request, rebase before it because the open refactoring pull requests change the locale files in other
   sections; rebase-merge.

## Risks

- **A hair of difference from the layer's default.** The layer's dark secondary and tertiary use a chroma 0.01 lower than
  the light ones; one chroma per preset cannot give both. Decision D3 gives the two default presets a dark chroma. If the
  layer changes its defaults, the test in `check-appearance.ts` (derive default equals theme) fails and says so.
- **An old caller of the action.** An agent or script that sends `accent` to `settings.appearance.set` would have been
  ignored silently; the guard in `setAsync` turns it into an error naming `primary`.
- **Mixed versions.** A second device on the older build reads version 2 without `accent` and shows the default primary
  until updated (edge case in the spec; accepted, the vault has no users on mixed versions).
- **Locale merge.** Two open pull requests edit `de.json` and `en.json` elsewhere; rebase before opening the pull
  request and keep the appearance keys together.

## Complexity Tracking

No constitution violations to justify.
