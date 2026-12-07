# Implementation Plan: haex-vault moves to the renamed neutral tokens

**Branch**: `feat/neutral-rename` | **Date**: 2026-12-07 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/115-neutral-token-rename/spec.md`

## Summary

haex-vault takes the layer release `ui-v0.3.1` (step 1) and drops the neutral meaning of `secondary` and `accent` in
one change: the pin moves, the host's stylesheet stops copying what the layer provides, every old neutral class in
`src/` is renamed by its meaning (`muted`, `hover`, `sidebar-hover`), the appearance code names the tokens its
"component" and "text" controls drive the new way and stops writing the neutral `secondary`, and the rename table of
spec 108 goes. The layer's design check runs for the host and is wired into CI; its colour rules are silenced by one
exception with a reason until a follow-up decides the 22 literals. Painted values are compared before and after in the
end to end rig.

The one open technical question is how the host reads the layer's theme without a copy (R2 in
[research.md](research.md)): the layer is fetched into a clone with a random directory name, which no stylesheet
import can name. The plan answers it with a pinned development dependency and keeps the status quo as the fallback.

## Technical Context

**Language/Version**: TypeScript 5 / Vue 3 / Nuxt 4.7 (static, `ssr: false`), Tailwind CSS 4, Node 22.19 (CI) for scripts

**Primary Dependencies**: `@haex-space/ui` (layer, `ui-v0.3.1`, revision `1ee8aa8f630cee11351301654c510e8ee2bb93a3`),
reka-ui, the layer's `scripts/check-design.js`

**Storage**: N/A. The stored appearance of a vault (keys `accent`, `window`, `container`, `component`, `text`) is not
touched (FR-005).

**Testing**: the repository's `check:*` scripts (`node --test`, among them `check-appearance*.ts` and
`check-extensions-host-tokens.ts`), the layer's design check, the end to end rig (`scripts/e2e`, Linux debug build)

**Target Platform**: Desktop (Linux, macOS, Windows) and Android; the stylesheet and the check are platform-independent

**Project Type**: Desktop and mobile app (Nuxt front end, Tauri shell); this change is front end and tooling only

**Performance Goals**: none; the generated stylesheet gets smaller, not larger

**Constraints**: No visible change of the neutral colours in either scheme (SC-001); one change set (FR-010); the pin is
a full commit SHA (constitution IV); no machine-local path in committed configuration (constitution II)

**Scale/Scope**: 40 old neutral findings in 25 files under `src/`; one stylesheet of 424 lines; 5 appearance and
extension files; 7 test and rig files

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

| Principle                                         | Result                                                                                          |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| I. No secrets in git                              | Pass. Nothing secret is involved.                                                               |
| II. No local absolute paths                       | Pass. The check configuration and the stylesheet use repository-relative or package paths only. |
| IV. Cross-repo references pin immutable revisions | Pass. The layer is pinned by full commit SHA (`1ee8aa8f63…`), as before.                        |
| V. External sources opt-in                        | Pass. The layer is already an allowed dependency; no new source.                                |
| VI. Self-modifying instructions review-gated      | Pass. A new CI step is a reviewable change in the pull request.                                 |
| Workflow: no squash-merge, Conventional Commits   | Applies to landing: the pull request is rebase-merged or merged by merge commit.                |

Re-check after design: unchanged. No violations, nothing to justify.

## Design check (UI)

design: this feature has no user-facing UI, nothing to check.

It is a refactoring whose purpose is that no screen changes; the check of spec 107's `DESIGN.md` does not apply. The
look is held by SC-001 and SC-003 instead.

## Reuse

**Reused as it is**

- The layer's design check, `scripts/check-design.js` of `@haex-space/ui` (spec 107). The host adds only a
  configuration file; no second check is written.
- The layer's theme (`assets/css/theme.css`), compact mode and component classes. The host stops copying them.
- `derive`, `fitTint`, the contrast pairs (`src/lib/appearance/derive.ts`, `contrast.ts`, `oklch.ts`): unchanged logic.
- `hostTokensOf` and `HOST_TOKEN_NAMES` (`src/lib/extensions/hostTokens.ts`): the map of spec 108 stays the interface.
- The appearance end to end helpers `theme()` and `runAction()` (`scripts/e2e/lib/appearance.ts`,
  `lib/settings.ts`) for the before and after comparison.

**Extended**

- `src/lib/appearance/tokens.ts` (`TOKEN_CONTROL`, `DEFAULT_LIGHTNESS`, `TEXT_PAIRS`): keys `accent`, `accent-foreground`,
  `sidebar-accent`, `sidebar-accent-foreground` become `hover`, `hover-foreground`, `sidebar-hover`,
  `sidebar-hover-foreground`; `secondary` and `secondary-foreground` are dropped (the layer's brand role, not derived
  here). Callers: `derive.ts`, `useAppearance.ts`, `hostTokens.ts`, `scripts/check-appearance*.ts`.
- `src/lib/extensions/hostTokens.ts`: loses `RENAMED` and `NEUTRAL_SECONDARY`; the loop keeps `HOST_TOKEN_NAMES.includes`.
  Callers: `useExtensionHost.ts`, `scripts/check-extensions-host-tokens.ts`.
- `src/assets/css/tailwind.css`: reduced to what the host adds (R3). Caller: the whole front end.
- `package.json` scripts and `.github/workflows/ci.yml`: one `check:design` entry and one CI step, like the other
  `check:*` scripts.
- `scripts/e2e/scenarios/appearance-basic.test.ts`, `appearance-sync-two-devices.test.ts`,
  `extension-context-tokens.test.ts`, `scripts/e2e/lib/appearance.ts`: token names move.

**New**

- `design-check.config.json` (repository root): the host's configuration. Candidates looked at: none exist; the layer's
  own configuration is for its monorepo. File: repository root, beside `package.json`.
- `scripts/check-neutral-tokens.ts` is **not** added: the layer's check covers it (FR-007); a second guard would be the
  slightly different copy the reuse rule forbids.
- The before and after painted-token comparison scenario (`scripts/e2e/scenarios/neutral-tokens-equal.test.ts`): no
  existing scenario reads a table of painted neutral tokens in both schemes; `appearance-basic.test.ts` reads single
  values and is at the size where a second concern should not be added.

## Project Structure

### Documentation (this feature)

```text
specs/115-neutral-token-rename/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── check-config.md
└── tasks.md             # by the tasks step
```

### Source Code (repository root)

```text
design-check.config.json                       # new: the host's check configuration
nuxt.config.ts                                 # the layer reference (pin / package)
package.json                                   # the layer dependency, the check:design script
pnpm-lock.yaml
.github/workflows/ci.yml                       # a check:design step
src/assets/css/tailwind.css                    # reduced to the host's own additions
src/lib/appearance/{tokens,derive}.ts          # new names, secondary dropped
src/lib/extensions/hostTokens.ts               # rename table removed
src/components/**, src/pages/**                # the 40 renames in 25 files
scripts/check-appearance*.ts, check-extensions-host-tokens.ts   # new names
scripts/e2e/lib/appearance.ts, scenarios/{appearance-*,extension-context-tokens,neutral-tokens-equal}.test.ts
```

**Structure Decision**: Existing front end layout; no new directory. The single new file besides the configuration is
the rig scenario, in the existing scenario folder.

## Phases

1. **Spike (T001).** In a worktree with its own `node_modules`: add the layer as a pinned development dependency,
   point `extends` and the stylesheet import at it, run `pnpm generate`, and run the check script from it. If it works,
   continue with R2 option A; if not, fall back to option B (R2) and keep the stylesheet copy.
2. **Measure before.** Run the new rig scenario on `main` and keep the painted values (the "before" side of SC-001).
3. **Move the layer and the stylesheet.** Pin, stylesheet, `check:design` with `migration: true` (it stays on, FR-007).
4. **Rename the code**, appearance first (it defines the names), then `src/`, then the tests and the rig; the
   check's finding list drives the work to zero.
5. **Verify.** Painted values after, tinted appearance, the five screens by eye, `check:design` green with
   `migration: true`, CI step, the repository's checks.
6. **Land** as one pull request (rebase-merge).

## Complexity Tracking

No constitution violations. The one deviation from "bump the pin" is R2 (a dependency instead of a second fetch); it
removes the duplicate stylesheet rather than adding machinery.
