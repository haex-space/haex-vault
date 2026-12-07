# Tasks: One design system for haex-vault and the haextensions (the UI layer)

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Where**: every code task is in the **haextension** repository, in the layer `packages/haex-ui` (written `P/` below).
Paths are relative to the haextension checkout. Only T001-T003 and the last phase touch holzi (this spec's own files).

**Tests**: required (FR-024; the constitution asks for tests with a behavior change). They run with `node --test` on
TypeScript files in `P/tests/` (research R2), live in files separate from the code, and are written first: see them
fail, then implement.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Format every touched Markdown or JSON file with prettier before committing; commits are Conventional Commits,
English, short, with no tool attribution lines. A pull request merges with rebase-merge or a merge commit, never squash.

**Stories** (spec.md): US1 a new extension looks like haex-vault · US2 three brand roles apart from the neutral
surfaces · US3 the plugin applies the host's token map · US4 `DESIGN.md` · US5 `check:design`.

## Pull requests (plan.md, "Stages")

| PR  | Tasks     | Delivers                                                         |
| --- | --------- | ---------------------------------------------------------------- |
| A   | T001-T028 | Foundational, US1, US2: token lists, theme, the layer's 26 files |
| B   | T029-T034 | US3: the plugin                                                  |
| C   | T035-T046 | US5: the check                                                   |
| D   | T047-T050 | US4: `DESIGN.md` and README                                      |
| H   | T051-T054 | holzi: this spec's documents, tasks ticked                       |

B, C and D start when A has merged; they are independent of each other.

Opened in `haex-space/haextension`: A = #194, B = #196, C = #195, D = #197 (B, C and D are stacked on A until it merges).

---

## Phase 1: Setup

- [x] T001 In the haextension checkout create a worktree for this work: `git fetch`, then
      `git worktree add .worktrees/design-system-ui -b feat/design-system-ui --no-track origin/main` (first check that
      `.worktrees` is ignored there and that `git log origin/main..HEAD` is empty). Work in it from now on.
- [x] T002 In `P/package.json` add the scripts `"test": "node --test tests/*.test.ts"` and
      `"check:design": "node scripts/check-design.js"`, and add `"scripts"` and `"DESIGN.md"` to `files` so that a
      consumer's dev dependency (research R1) carries the check and the document.
- [x] T003 Verify the baseline: run the layer's existing build or typecheck as haextension does it (read
      `apps/haex-notes/package.json` and the repository's CI for the command) and record in the PR description which
      commands are the gates, so later tasks can name them.

---

## Phase 2: Foundational (blocks US2, US3, US5)

The one list of token names (data-model.md, "Token lists").

- [x] T004 Write `P/tests/tokens.test.ts` first: `HOST_TOKEN_NAMES` and `FIXED_TOKEN_NAMES` are disjoint; the host list
      equals the names of contracts/theme.md ("Brand roles" and "Neutral surfaces and text": 27 names, no `accent`,
      no `sidebar-accent*`); the fixed list equals the "Fixed colours" row; `parseTokenMap` keeps known names with a
      valid colour, accepts names with and without `--`, drops unknown names, non-strings and invalid colours without
      throwing, and returns `{}` for `null`, arrays and non-objects.
- [x] T005 Create `P/lib/tokens.ts` with `HOST_TOKEN_NAMES`, `FIXED_TOKEN_NAMES` (names without `--`), a colour
      validator (hex, `rgb`/`rgba`, `hsl`/`hsla`, `oklch`, `oklab`, `color-mix` of those, CSS colour names) and
      `parseTokenMap(input: unknown): Record<string, string>` returning names with the `--` prefix
      (contracts/token-map.md). Make T004 pass.

**Checkpoint**: the token lists exist and are tested.

---

## Phase 3: User Story 1 - A new extension looks like haex-vault without styling of its own (Priority: P1)

**Goal**: spacing, radius, type scale and the compact mode come from the layer.

**Independent Test**: an app that extends the layer and declares none of these matches holzi's spacing, radius and
type steps, and below 768 px the touch sizes (quickstart 1; the colour part of it completes with US2).

- [x] T006 [US1] Split holzi's `src/assets/css/tailwind.css` (read-only, in the holzi checkout) into what styles the
      layer's controls (moves) and what styles holzi's own elements (`.chat-markdown`, the dialog scrollbar gap
      `[role='dialog'] > …`, anything with holzi class names; stays). Write the result as a table under R8 in
      `specs/107-design-system-tokens/research.md` (holzi checkout) and use it for T007-T009.
- [x] T007 [US1] In `P/assets/css/theme.css` add `--spacing: 0.275rem` and `--radius: 0.625rem` with the derived steps
      the file already has, as `@theme` (not `inline`) so they stay runtime-changeable (FR-006, FR-007). holzi keeps
      its own copy until its step (FR-009).
- [x] T008 [US1] In the same file add the compact mode below 768 px exactly as the table of T006 lists it: the type
      steps as `:root` variables (`--text-xs` … `--text-lg` with their line heights), the least height for plain
      buttons (`button:not([data-slot], .haex-dense)` and `[role='button']:…`), the layer's control sizes through
      `[data-slot=…]` (buttons 48/44 px, inputs, input groups, select triggers, textarea font size), and menu and list
      entries (`[role='menuitem' | 'menuitemcheckbox' | 'menuitemradio' | 'option']` at least 48 px with the icon
      growth). Keep the rules unlayered (research R8) and the opt-out class `haex-dense`.
- [x] T009 [US1] Check the scanning: the layer's `@source` lines still make Tailwind emit every class the layer's
      components and `lib/` use (the file's first line already covers `lib`); build the sample app of quickstart 1 and
      confirm no layer utility is missing in its stylesheet.

**Checkpoint**: spacing, radius, type and compact mode are in the layer; colours follow in US2.

---

## Phase 4: User Story 2 - Three brand roles apart from the neutral surfaces (Priority: P1)

**Goal**: `primary`/`secondary`/`tertiary` as brand roles, `muted`/`hover`/`sidebar-hover` as neutral surfaces, the
layer's components converted, all of it runtime-changeable.

**Independent Test**: quickstart 2 (roles follow a runtime change, neutral surfaces stay neutral) and 3 (no old
neutral use in the layer).

### Tests for User Story 2

- [x] T010 [P] [US2] Write `P/tests/theme.test.ts`: read `P/assets/css/theme.css` and assert (a) every name in
      `HOST_TOKEN_NAMES` is declared in `:root` and in `.dark`, (b) every colour variable declared there is in the host
      or the fixed list, (c) no overlap, (d) every colour token has its `--color-*` mapping in `@theme inline`, (e) no
      `--accent*`, `--sidebar-accent*` and no `brand-from`/`brand-to` remains, (f) no declared colour value is a
      literal outside `:root`/`.dark` blocks.
- [x] T011 [P] [US2] In the same file add the defaults' test (research R7): for each `-foreground` and its role in the
      light and the dark scheme the contrast is at least 4.5:1 (write a small OKLCH-to-sRGB luminance helper in the
      test; holzi's `src/lib/appearance/contrast.ts` is the model), and the OKLab distance between `tertiary` and
      `warning` is above a threshold chosen in T016 and written into the test.

### Implementation for User Story 2

- [x] T012 [US2] In `P/lib/tokens.ts` add `checkTokenParity(themeCss: string, lists)` (contracts/token-map.md) and use
      it in T010's test; export it for holzi's step 3.
- [x] T013 [US2] In `P/assets/css/theme.css` `:root` and `.dark`: add `--secondary` / `--secondary-foreground` as the
      brand role (Fuchsia: holzi's former `--brand-to`, dark step as the primary's), `--tertiary` /
      `--tertiary-foreground`, `--hover` / `--hover-foreground`, `--sidebar-hover` /
      `--sidebar-hover-foreground`; remove the neutral `--secondary*`, `--accent*`, `--sidebar-accent*`. Neutral
      defaults for `muted` and `hover` use the values `secondary`/`accent` had. The primary stays Sky as holzi has it
      (the file's current teal primary is replaced).
- [x] T014 [US2] In the file's `@theme inline` block add `--color-secondary`, `--color-secondary-foreground`,
      `--color-tertiary`, `--color-tertiary-foreground`, `--color-hover`, `--color-hover-foreground`,
      `--color-sidebar-hover`, `--color-sidebar-hover-foreground`; remove `--color-accent*` and
      `--color-sidebar-accent*`.
- [x] T015 [US2] Make T010 pass; run `node --test tests/theme.test.ts tests/tokens.test.ts` in `P/`.
- [x] T016 [US2] Choose the Amber values (research R7): start from `oklch(0.769 0.188 70.08)` light, measure the
      OKLab distance to `--warning`, move toward gold if the two read as one, write the threshold into T011's test, and
      make T011 pass.
- [x] T017 [P] [US2] Convert `P/components/shadcn/badge/index.ts`, `button/index.ts`, `toggle/index.ts`,
      `item/index.ts`, `tags-input/item.vue` per the mapping of contracts/theme.md (neutral `secondary` → `muted`,
      `text-secondary-foreground` → `text-foreground`, `accent` → `hover`, `accent-foreground` →
      `hover-foreground`); the button's `secondary` variant keeps its name and becomes the neutral `muted` look.
- [x] T018 [P] [US2] Convert `P/components/shadcn/calendar/CellTrigger.vue`, `Cell.vue`, `index.vue` the same way.
- [x] T019 [P] [US2] Convert `P/components/shadcn/command/Item.vue` and `select/Item.vue`.
- [x] T020 [P] [US2] Convert `P/components/shadcn/context-menu/CheckboxItem.vue`, `Item.vue`, `RadioItem.vue`,
      `SubTrigger.vue`.
- [x] T021 [P] [US2] Convert `P/components/shadcn/dropdown-menu/CheckboxItem.vue`, `Item.vue`, `RadioItem.vue`,
      `SubTrigger.vue`.
- [x] T022 [P] [US2] Convert `P/components/shadcn/dialog/Content.vue`, `dialog/ScrollContent.vue`,
      `sheet/SheetContent.vue` (the close button's open state uses the neutral surface).
- [x] T023 [P] [US2] Convert `P/components/shadcn/sidebar/index.ts`, `SidebarGroupAction.vue`,
      `SidebarMenuAction.vue`, `SidebarMenuBadge.vue`, `SidebarMenuSubButton.vue` (`sidebar-accent` →
      `sidebar-hover`).
- [x] T024 [P] [US2] Convert `P/components/ui/select-action/index.vue`.
- [x] T025 [US2] Search the whole layer for what the file list of this phase did not cover:
      `grep -rnE "(accent|secondary)" P/components P/lib P/plugins P/assets` and decide each remaining hit (a brand use
      keeps `secondary`; a neutral use is converted). Record the decisions in the PR description.
- [x] T026 [US2] Check the layer's own colour hygiene by hand until US5 exists: no `bg-[#…]`, no palette classes
      (`bg-blue-500`) in `P/components`; list any in the PR for T040's exception list or conversion.
- [x] T027 [US2] Run the quickstart's steps 2 and 3 by hand in the sample app (roles change at runtime; hover, selected
      row, chip and secondary button stay neutral with strong role colours).
- [x] T028 [US2] Open pull request A in haextension (T001-T028) citing this spec as
      `haex-space/haex-vault@<sha>:specs/107-design-system-tokens/spec.md` where `<sha>` is the commit of the merged
      docs (T054); describe the pin the holzi step must take.

**Checkpoint**: the layer carries the roles, the neutral surfaces and the non-colour tokens, all tested.

---

## Phase 5: User Story 3 - An extension shows the colours the user chose (Priority: P2)

**Goal**: a plugin applies a host-sent map to `<html>` and removes what a later map omits.

**Independent Test**: `node --test tests/apply-tokens.test.ts`; a host that sends the map arrives with step 2 of the
design.

- [x] T029 [P] [US3] Write `P/tests/apply-tokens.test.ts` first with a stub element that has a `style` object with
      `setProperty` and `removeProperty`: first map sets known entries; a changed map updates and removes the omitted
      names it set before; the same map twice is idempotent; an unknown name, a non-string and an invalid colour are
      dropped while the rest applies; an empty map and `null` remove all it set; a property it never set is never
      removed; a map for the other scheme replaces the previous one completely.
- [x] T030 [US3] In `P/lib/tokens.ts` add `applyTokens(el, next, applied): Set<string>` as in
      contracts/token-map.md (pure; the element is a parameter). Make T029 pass.
- [x] T031 [US3] Create `P/plugins/apply-host-tokens.client.ts`: read `useNuxtApp().$haexVault` duck-typed (no import of
      the SDK), `watch` its `state.value.context` with `immediate: true`, take `context.tokens`, call `parseTokenMap`
      and `applyTokens` on `document.documentElement`, keep the `applied` set in the closure. Do nothing when
      `$haexVault` or `tokens` is absent (research R6).
- [x] T032 [US3] Add a test of the plugin's wiring in `P/tests/apply-host-tokens.test.ts`: with a stub `useNuxtApp`
      whose `$haexVault.state` is a ref, a context change updates the stub element; with no `$haexVault` nothing
      throws and nothing is set.
- [x] T033 [US3] Confirm the layer registers the plugin for apps that extend it (Nuxt picks up `plugins/*`; compare
      with `ssr-width.ts`) by building the sample app and finding the plugin in its client bundle.
- [x] T034 [US3] Open pull request B (T029-T034). Describe for the step-2 author that the field is `tokens` and the
      shape is contracts/token-map.md.

---

## Phase 6: User Story 5 - Deviations are found by a check (Priority: P2)

**Goal**: `check:design` reports what would miss a runtime colour change, with exceptions that need a reason.

**Independent Test**: quickstart 5 (planted violations found, exception rules).

### Tests for User Story 5

- [x] T035 [P] [US5] Create the fixtures in `P/tests/fixtures/design-check/`: one source per kind
      (`literal.vue` with `#0ea5e9` and `rgb(0 0 0)`, `palette.vue` with `bg-blue-500` and `dark:text-rose-300`,
      `arbitrary.vue` with `bg-[#0ea5e9]` and `text-[red]`, `old-neutral.vue` with `bg-accent`,
      `hover:bg-secondary`, `var(--sidebar-accent)`), and `clean.vue` (tokens only, `bg-black/50`, `url(#clip)`,
      `href="#top"`).
- [x] T036 [P] [US5] Write `P/tests/design-check-rules.test.ts`: the exact findings (rule, file, line) for each
      fixture, none for `clean.vue`, the theme file skipped, and `old-neutral` silent when `migration` is false.
- [x] T037 [P] [US5] Write `P/tests/design-check-config.test.ts`: exit code 2 for a missing config, invalid JSON, a wrong
      type, an absolute `themeFile`, a non-git directory; an exception with no `reason`, an empty `path`, an unknown
      rule, or one that matches no file or silences nothing yields an `exception` finding (exit 1); a valid exception
      silences its findings (exit 0).

### Implementation for User Story 5

- [x] T038 [US5] Create `P/scripts/design-check/config.js`: read and validate `design-check.config.json` (data-model.md,
      "Check configuration") and return typed errors for exit code 2.
- [x] T039 [US5] Create `P/scripts/design-check/files.js`: list the files with `git ls-files`, filter by the extensions
      `.vue`, `.ts`, `.css`, `.html` and the config's `include`; exit 2 when not a git checkout (research R4).
- [x] T040 [US5] Create `P/scripts/design-check/rules.js` with the rules `colour-literal`, `palette-class`,
      `arbitrary-colour`, `old-neutral` and the exception validation, exactly as contracts/check-design.md and
      research R3 and R5 state them (not flagged: `black`, `white`, `transparent`, `current`, `inherit`, `url(#…)`,
      `href="#…"`).
- [x] T041 [US5] Create `P/scripts/design-check/report.js` (finding lines `<file>:<line>  <rule>  <match>  <message>`,
      sorted; the one-line summary; exit codes) and `P/scripts/check-design.js` (the CLI with `--config`). Make T036 and
      T037 pass.
- [x] T042 [US5] Create the layer's own `P/design-check.config.json` (`themeFile` =
      `packages/haex-ui/assets/css/theme.css`, `migration` as T025 left it) and run `pnpm check:design` against the
      layer. Fix or list each finding (exceptions with a reason) until it exits 0.
- [x] T043 [US5] Run the check from the repository root against `apps/` in report-only mode (do not commit a config for
      the apps) and record the finding counts per rule in the PR description: this is the baseline of step 4.
- [x] T044 [US5] Time it on the haextension repository; it must complete in under 30 s (SC-005). If not, fix the
      slowest rule before going on.
- [x] T045 [US5] Prove the consumer path of research R1 once: in a scratch directory outside the repository run
      `pnpm add -D "github:haex-space/haextension#<sha>&path:/packages/haex-ui"` with the merged commit and run
      `node node_modules/@haex-space/ui/scripts/check-design.js` there with a one-file config; record the result in the
      PR description.
- [x] T046 [US5] Open pull request C (T035-T046).

---

## Phase 7: User Story 4 - The look is written down in one short document (Priority: P2)

**Goal**: one `DESIGN.md` in the layer that names tokens and repeats no value.

**Independent Test**: quickstart 6; SC-006 and SC-007.

- [x] T047 [US4] Write `P/DESIGN.md` with the nine sections of the design (atmosphere, colour roles, typography,
      components, layout, depth, do and don't, responsive behaviour, agent guide). Name tokens, never values. Include:
      the purpose of each role, the neutral surfaces, that status colours are never brand accents and the reverse (and
      why Amber needs care next to `warning`), the compact mode and `haex-dense`, how an exception to the check is
      declared, and "a missing building block is added to the layer first, then used everywhere".
- [x] T048 [US4] Add a test `P/tests/design-md.test.ts` that fails if `DESIGN.md` contains a colour literal, an
      `oklch(…)` value, or a `rem`/`px` value that is a theme value (read from `theme.css`): SC-007 as an automated
      check.
- [x] T049 [US4] Update `P/README.md`: the roles and surfaces, the plugin, `check:design` with the dev-dependency form of
      research R1, and a pointer to `DESIGN.md`. Replace the README's example `--primary: oklch(0.65 0.17 180)`
      override with a note that the layer's defaults are the haex look and an app overrides nothing.
- [x] T050 [US4] Open pull request D (T047-T050); the agent-guide section changes future runs' instructions, so it
      lands only through review (constitution VI).

---

## Phase 8: Polish and holzi documents

- [x] T051 In holzi, after A-D merged, put the merged haextension commit into the spec as the layer revision the
      holzi step pins (`specs/107-design-system-tokens/plan.md`, "Summary") and tick the tasks of A-D here.
- [x] T052 [P] In holzi update `docs/plans/2026-12-03-design-system-design.md` "Open points": tick what steps 1 settled
      (dark-scheme equality, the exception list's first entries) and add the baseline counts of T043.
- [ ] T053 Run the quickstart of this spec end to end once on the merged layer (all six parts) and note the result in
      the holzi PR. Run 2026-12-07 on haextension `390d6bb`: parts 2 to 6 pass (3: `check:design` green with
      `migration` on and off; 4: 70 of 70 unit tests; 5: three findings and exit 1, an exception with a reason silences
      them, one without a reason or silencing nothing is a finding; 2: a runtime change of the three roles repaints
      and hover and muted stay neutral; 6: no colour or size value in `DESIGN.md`). Part 1 was done on
      the token level only: `haex-notes` without its own `--primary` lines shows Sky, Fuchsia and gold in the light
      scheme (and their dark values in the dark scheme). Against the host's painted tokens (light and dark, 26 values
      read in the rig) the neutral surfaces, text, borders, `primary`, status colours, charts, radius, spacing and
      font size are equal. `secondary` (neutral in the host), `tertiary`, `hover`, `hover-foreground` and
      `sidebar-hover` (unset in the host) differ because the host still pins the layer from before step 1, so they
      are for the host's pin bump (step 3). The side-by-side look of the five screen kinds was not compared by eye:
      an app outside the host renders only an error page.
- [x] T054 Open the holzi pull request for the spec documents (this directory, the design doc) from branch
      `docs/design-system`: before pushing, `git fetch` and check `git log origin/main..HEAD`; use the `gh` account
      holzi's remote needs and fall back to `gh api` if `gh pr create` fails on GraphQL; after the merge give the SHA
      to T028.

---

## Dependencies and order

- Phase 1 → Phase 2 → Phase 3 and Phase 4 (both edit `theme.css`, so they run one after the other; US1 first) → PR A.
- US3 (T029-T034), US5 (T035-T046) and US4 (T047-T050) need A merged; they are independent of each other.
- Within a phase the tests come first; `[P]` tasks touch different files.
- T028 needs the docs merged (T054) for the spec's commit SHA; open A as a draft earlier if A is ready first.
- The holzi migration (step 3) and the extensions' migration (step 4) are other specs and need A-C.

## Parallel examples

```text
After T005:   T006 then T007-T009 (US1), then T010 ∥ T011 (US2 tests)
In US2:       T017 ∥ T018 ∥ T019 ∥ T020 ∥ T021 ∥ T022 ∥ T023 ∥ T024  (after T013-T015)
After PR A:   T029-T034 (US3) ∥ T035-T046 (US5) ∥ T047-T050 (US4)
In US5:       T035 ∥ T036 ∥ T037 (tests), then T038 ∥ T039 ∥ T040
```

## Implementation strategy

- **MVP**: PR A. After it the layer has the roles, the neutral surfaces and the non-colour tokens, so an extension that
  extends it looks like haex-vault. Nothing in holzi changes until its pin moves.
- **Then** C before B and D if the migration steps are next: the check's `old-neutral` rule and baseline (T043) are
  what the holzi and the extension steps work from. B is needed only when step 2 (the host's `tokens`) lands.
- A pull request stays green alone: A has no dependency on B-D, and B-D add files only.
