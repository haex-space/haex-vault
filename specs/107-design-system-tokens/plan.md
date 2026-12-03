# Implementation Plan: One design system for haex-vault and the haextensions (the UI layer)

**Branch**: `docs/design-system` | **Date**: 2026-12-03 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/107-design-system-tokens/spec.md`; agreed design in
[`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md)

## Summary

This spec is step 1 of four of the design. All of its code lands in the **haextension** repository, in the layer
`packages/haex-ui` (cited as `haex-space/haextension@c8c187481cf480623d057f9fe98743d392053a8b:packages/haex-ui`);
holzi only keeps the spec and, in later steps, consumes the result. Pull requests A-D are merged; the layer revision
the holzi step pins is `haex-space/haextension@bd8883f2c59adf48d84d9b70ad205f39d5afcf4a:packages/haex-ui` (PR 197, the last of A-D). Five deliverables, in the order they can land:

1. **Theme (stories 1, 2)**: `assets/css/theme.css` gets the brand roles `primary`/`secondary`/`tertiary`, the neutral
   surfaces `muted`/`hover`/`sidebar-hover`, and what holzi carries locally for the layer's components today: spacing,
   radius, type scale, the compact mode below 768 px (holzi's chat-markdown headings and monospace stack stay in holzi). The layer's own components move off the old neutral
   meaning of `secondary`/`accent` (26 component files; `ui/select-action` only names a variant) in the same change.
2. **Token list (interface to steps 2-3)**: `lib/tokens.ts` is the one list of the token names a host may send
   (`HOST_TOKEN_NAMES`) and of the colour tokens it never sends (`FIXED_TOKEN_NAMES`). The plugin, the check and, in
   the later steps, the host and holzi's appearance code read it.
3. **Plugin (story 3)**: `plugins/apply-host-tokens.client.ts` applies a map of token names and values to `<html>`
   from the app's `$haexVault` context when one is there (a soft dependency: duck-typed, the layer does not depend on
   the SDK).
4. **Check (story 5)**: `scripts/check-design.js` plus pure rule modules and tests; exceptions live in a
   `design-check.config.json` of each consuming repository. The layer is installed into a repository as a pinned
   git-subdirectory dev dependency, so the script has a stable path (research R1).
5. **`DESIGN.md` (story 4)** in the layer, and the layer's README updated.

No change in holzi's code in this spec; the migration of holzi and of the extensions are steps 3 and 4 of the design
and get their own specs.

## Technical Context

**Language/Version**: TypeScript (type stripping by Node, as holzi's `scripts/check-*.ts`; Node 22.19+), CSS (Tailwind
CSS v4), Vue 3 / Nuxt 4 for the plugin

**Primary Dependencies**: none new at runtime; the layer's existing peers (`tailwindcss`, `tw-animate-css`, `nuxt`,
`vue`, `reka-ui`). The check uses Node's standard library only (no parser dependency, research R3).

**Storage**: N/A. The exception list is a JSON file per consuming repository.

**Testing**: `node --test` on TypeScript test files in the layer (`packages/haex-ui/tests/`), the same runner holzi's
`check:*` scripts use; the layer has no test runner today and gets none beyond that. The plugin's logic is a pure
function (`applyTokens`) so it is tested without a browser; a Playwright-free DOM stub covers `<html>.style`.

**Target Platform**: the webview of haex-vault (WebKitGTK, WKWebView, Android WebView, WebView2) for the theme and the
plugin; Node on a developer machine and in CI for the check.

**Project Type**: a Nuxt layer (CSS, components, plugin) with a dev tool (the check) in the same package.

**Performance Goals**: the check scans a repository in under 30 s (SC-005); the plugin applies a map within one frame
(SC-004).

**Constraints**: the theme variables must stay runtime-changeable (FR-006), so `@theme inline` maps and no value is
baked into a class; the layer must not depend on holzi or on the SDK; no alias of an old token name (spec
assumption).

**Scale/Scope**: about 100 files use the old neutral names across the layer (27), holzi (25) and the extensions (52);
this spec converts the layer's 27 only. 41 shadcn components in the layer.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

| Principle                                         | Check                                                                                                                                                               |
| ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                              | Pass. Only CSS, TypeScript and Markdown; no key material.                                                                                                           |
| II. No local absolute paths                       | Pass. All paths in the committed files are repository-relative; the config's paths are globs relative to the repository root.                                       |
| III. Identity is device-independent               | Pass. Nothing identifies a project by path.                                                                                                                         |
| IV. Cross-repo references pin immutable revisions | Pass. References to the layer cite `haex-space/haextension@<sha>:<path>`; the dev dependency of the check is pinned by the full commit SHA (research R1).           |
| V. External sources opt-in                        | Pass. Open Design is not adopted (design decision 2); no atom, skill or allowlist entry changes.                                                                    |
| VI. Self-modifying instructions review-gated      | Pass. `DESIGN.md` has an agent guide section, i.e. it is an instruction document for future runs; it lands through a reviewed pull request only.                    |
| VII. Relay unavailability                         | Not affected.                                                                                                                                                       |
| VIII. No concealment instructions                 | Pass.                                                                                                                                                               |
| Workflow                                          | Topic branch, pull request, rebase-merge or merge-commit (no squash), Conventional Commits; the spec/plan PR in holzi and the code PRs in haextension are separate. |

Post-design re-check (after Phase 1): unchanged; the contracts add no new external source and no path.

## Project Structure

### Documentation (this feature)

```text
specs/107-design-system-tokens/
├── plan.md              # This file
├── research.md          # Phase 0: R1-R9
├── data-model.md        # Phase 1: tokens, token map, config, finding
├── quickstart.md        # Phase 1: how to verify by hand
├── contracts/
│   ├── theme.md         # the token table: names, roles, neutral mapping, defaults
│   ├── token-map.md     # host -> extension map and the plugin's behaviour
│   └── check-design.md  # CLI, config file, rules, finding format, exit codes
├── checklists/requirements.md
└── tasks.md             # Phase 2 ($speckit-tasks, not created here)
```

### Source Code (the haextension repository)

```text
packages/haex-ui/
├── assets/css/
│   ├── theme.css                 # roles, neutral surfaces, spacing, radius, type, compact mode
│   └── tailwind.css              # (existing) unchanged unless the theme import order needs it
├── components/shadcn/**          # the 26 files that used neutral secondary/accent move to muted/hover
├── DESIGN.md                     # new
├── README.md                     # updated: the roles, the plugin, the check
├── lib/
│   └── tokens.ts                 # HOST_TOKEN_NAMES, FIXED_TOKEN_NAMES, parseTokenMap, applyTokens
├── plugins/
│   └── apply-host-tokens.client.ts
├── scripts/
│   ├── check-design.js           # CLI entry
│   └── design-check/
│       ├── config.js             # read and validate design-check.config.json
│       ├── files.js              # list the repository's source files
│       ├── rules.js              # colour literal, palette class, arbitrary colour, old neutral, token parity
│       └── report.js             # findings -> text, exit code
├── tests/
│   ├── tokens.test.ts
│   ├── theme.test.ts             # parity of theme.css and the token lists
│   ├── design-check-rules.test.ts
│   ├── design-check-config.test.ts
│   └── fixtures/                 # one source per violation kind, one clean
├── design-check.config.json      # the layer's own exceptions (empty at the start)
└── package.json                  # "files" + scripts + "bin"; test script
```

**Structure Decision**: the layer is the single home of tokens, plugin, check and document (design decision 1); the
check is a script of the layer rather than a package of its own, and consuming repositories run it from their
`node_modules` through a pinned git-subdirectory dev dependency (research R1). Tests sit next to the code in the
layer.

## Stages

Each stage is a pull request in haextension and keeps the layer's own check green. They are independent of holzi.

| Stage | Content                                                                                                                                      | Stories | Verifies by                                                                                        |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------- | -------------------------------------------------------------------------------------------------- |
| A     | `theme.css`: roles, neutral surfaces, spacing, radius, type, compact mode; the 26 component files; `tokens.ts` lists; `theme.test.ts` parity | 1, 2    | tests; a sample app extending the layer beside holzi, light/dark, narrow and wide (quickstart 1-3) |
| B     | Plugin and `applyTokens`, tests                                                                                                              | 3       | tests; quickstart 4                                                                                |
| C     | Check: rules, config, CLI, tests, the layer's own config; run against the layer, report-only against an app                                  | 5       | tests; planted violations (quickstart 5)                                                           |
| D     | `DESIGN.md`, README                                                                                                                          | 4       | review against SC-006, SC-007                                                                      |

A is first because B-D name its tokens. B-D can then proceed in parallel. The holzi pin moves only in step 3 of the
design; until then the layer's new `theme.css` is not consumed, which is why nothing in holzi breaks in this spec.

## Risks

- **A one-pass rename with a name that keeps a valid class** (`bg-secondary`): the layer's 26 files are converted in
  stage A and verified by the old-neutral rule (R5) run against the layer with an empty exception list. The apps are
  covered by the same rule in their own steps.
- **Tertiary against `warning`**: Amber was 0.047 from it and moved to gold (research R7); the contrast and
  distinguishability are checked by the contrast test of the appearance code's rules re-used as a test of the
  defaults, not by eye.
- **The `+10 %` spacing in games and drawing tools** can change their layouts; accepted as holzi did, recorded in the
  README, and the extension step looks at each.
- **Pinning two ways** (the Nuxt `extends` and the dev dependency) can drift: both must name the same commit. This
  spec does not guard it; the spec of step 3 (holzi) decides whether a test compares the two pins.

## Complexity Tracking

No violations to justify.
