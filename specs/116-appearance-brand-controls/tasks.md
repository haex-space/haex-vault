# Tasks: The appearance gets the brand colours secondary and tertiary

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Format**: `- [ ] T### [P] [US#] description with the file`. `[P]` means a different file and no open dependency.

**Order rule (Reuse)**: every "Extended" file is changed before the code that depends on it: presets and tokens before
the schema, the schema before `derive.ts` and before the settings code that reads it; the check scripts are written
before the code they test.

**Tests are part of the work**: the pure model is covered by the `check-appearance*.ts` scripts, written first and seen
failing, then made to pass; the rig proves the painted values.

**One change set**: all phases land in one pull request; the phases are an order of work, not releases.

## Phase 1: Setup

- [x] T001 In `.worktrees/appearance-controls` run `corepack pnpm install` (own `node_modules`; done when the worktree was
      made). Delete `.nuxt` and `node_modules/.c12` once and run `corepack pnpm exec nuxt prepare`; confirm
      `.nuxt/components.d.ts` points at `node_modules/.pnpm/@haex-space+ui…` and not at `.c12` (a stale layer copy broke
      the build of spec 115).
- [x] T002 Baseline, before any source edit: build the debug app from this tree (recipe in the memory notes: Nix shell,
      `CARGO_BUILD_JOBS=1`, frontend generated first, empty `beforeBuildCommand`) and copy the binary to the scratchpad
      as `haex-before`. With a scratch scenario (not committed, kept in the scratchpad) read the painted value of every name
      in `NAMES` of `scripts/e2e/scenarios/neutral-tokens-equal.test.ts` plus `tertiary`, light and dark, default and the
      tinted appearance of that scenario, and write them to a JSON file in the scratchpad (`states` keyed
      `default/light` …). This is the baseline of SC-001.
- [x] T003 [P] Record the layer's default values of the four new tokens from
      `node_modules/@haex-space/ui/assets/css/theme.css` (light and dark) in a scratch note; they must equal the numbers
      of research D3. Stop and tell the operator if they differ.

## Phase 2: Foundational — the model (blocks every story)

- [x] T004 `src/lib/appearance/presets.ts`: rename `ACCENT_PRESETS` to `BRAND_PRESETS`; add `fuchsia` (h 322, c 0.21,
      `cDark` 0.2) after `pink` and `gold` (h 90, c 0.17, `cDark` 0.16) after `yellow`; add the optional `cDark` to the
      `Preset` type; keep `TINT_PRESETS` and `presetKey`. Update every importer of `ACCENT_PRESETS` (grep).
- [x] T005 `src/lib/appearance/tokens.ts`: `TOKEN_CONTROL` uses `primary` for the old `accent` control and gains
      `secondary`, `secondary-foreground` (control `secondary`) and `tertiary`, `tertiary-foreground` (control
      `tertiary`); add `BRAND_CONTROLS = ['primary','secondary','tertiary']` and `BRAND_START` (research D3 table);
      `TintToken` and `TINT_TOKENS` exclude every brand control; `TEXT_PAIRS` gains the two foreground pairs;
      `CONTROL_PAIRS` stays for `primary` and `ring`.
- [x] T006 Tests first, expected to fail until T007 and T008. `scripts/check-appearance.ts`: rename `accent` to `primary`
      in every case; the test "derive(default) is exactly the default tokens of the layer's theme.css" covers the 27
      names (the four new ones included); a case that the default brand tokens equal the numbers of T003.
      `scripts/check-appearance-matrix.ts`: every preset of `BRAND_PRESETS` and custom colours for each of the three brand
      controls, both schemes: the text pair of the role is at least 4.5:1, a custom colour that needs it is adjusted with
      the reason `brand-contrast`, a preset is never adjusted; the control pairs stay for `primary`.
      `scripts/check-appearance.ts` also pins the dark default primary to `oklch(0.7 0.153 237)` and the light one to
      `oklch(0.628 0.137 237)` (the two ends the wordmark gradient now takes, SC-007).
      `scripts/check-appearance-file.ts`: stored-value cases (version 2 round trip; version 1 with `accent` Blue gives
      `primary` Blue and the default `secondary`/`tertiary`; `accent` and `primary` both present gives `primary`; one invalid
      field falls back alone; unknown version gives the default) with literals written in the test (research D8).
- [x] T007 `src/lib/appearance/schema.ts`: `CONTROLS` has the seven names; `Appearance` has `v: 2` and the new fields;
      `DEFAULT_APPEARANCE` (`sky`, `fuchsia`, `gold`, tints unchanged); `presetsFor` returns `BRAND_PRESETS` for the three
      brand controls; `parseAppearance` reads versions 1 and 2 as in `contracts/appearance-v2.md`; `serializeAppearance`
      writes version 2 in the fixed order. The file functions are US3.
- [x] T008 `src/lib/appearance/derive.ts`: one function for a brand role (start lightness from `BRAND_START`, the preset's
      `cDark` in the dark scheme, the label rule unchanged); `primary` keeps its text-and-control criterion, `secondary` and
      `tertiary` use the text criterion only (research D4); the reason `accent-contrast` becomes `brand-contrast`;
      `Adjustment.control` and the tokens for all three roles are returned. Run `node --test scripts/check-appearance.ts scripts/check-appearance-matrix.ts`; the cases of T006 pass, and the stored-value
      cases of `check-appearance-file.ts` pass too (its file cases stay red until T020, so the full `pnpm check:appearance`
      is run in T020).

**Checkpoint**: the pure model derives seven controls; the default equals the layer.

## Phase 3: User Story 1 - The person chooses secondary and tertiary (P1)

**Goal**: three brand rows in the settings that change the painted roles at once.
**Independent test**: the rig scenario of T014.

- [x] T009 [US1] `src/composables/useAppearance.ts`: `setAsync` throws for a patch key that is neither a control nor
      `windowHint`, naming the key (and `primary` for `accent`, research D7); check the comments that name the accent.
- [x] T010 [P] [US1] `src/lib/actions/settingsActions.ts`: `APPEARANCE_PROPERTIES` (`primary`, `secondary`, `tertiary`,
      `window`, `container`, `text`, `component`, `windowHint`), the descriptions of `set`, `reset` and the state, the
      `COLOR_CHOICE` text (brand presets now include `fuchsia` and `gold`; add `sky`, which it omitted), the window hint
      description ("primary colour"); `src/stores/settingsActionHandlers.ts` needs no change beyond types, confirm. Then run `pnpm export:eval-tools` and commit
      the changed `src-tauri/src/chat/eval/tools.json` (a generated snapshot of the catalog; `check:agent-actions` fails
      when it is stale).
- [x] T011 [P] [US1] `src/components/settings/AppearanceView.vue`: rows `primary`, `secondary`, `tertiary`, then `window`,
      `container`, `text`, `component`; the header comment; `AppearanceColorRow.vue` doc comment (`primary`, …); the header comment of `AppearanceWindowHint.vue` (it quotes the old
      German label);
      `ColorSwatches.vue`: `swatchColor` samples every brand control at `oklch(0.65 c h)` (condition from `=== 'accent'` to
      `BRAND_CONTROLS.includes`).
- [x] T012 [P] [US1] `src/i18n/locales/de.json` and `en.json`: `settings.appearance.primary` ("Primärfarbe" / "Primary
      colour"), `secondary`, `tertiary`; the old `accent` title removed; presets `fuchsia` ("Fuchsia") and `gold` ("Gold");
      `reasons.brand-contrast` replaces `accent-contrast`; the window hint label; `src/lib/settings/registry.ts`
      `settingKeys` lists the three keys. Keep the appearance keys together (open pull requests edit other sections).
      Run `pnpm check:settings`, and `pnpm check:agent-actions` after T010's export; fix what they report.
- [x] T013 [US1] `scripts/e2e/lib/appearance.ts` and `scripts/e2e/scenarios/appearance-basic.test.ts`: test ids
      `appearance-swatch-primary-…`, `appearance-add-primary`, the stored field `primary`; new steps: choose a preset for
      `secondary` and for `tertiary` and read the painted role and its text colour in both schemes (the other roles do
      not change), each within one second (`waitFor` with a 1000 ms limit, SC-004); a custom colour that needs adjusting shows
      the note.
- [x] T014 [US1] Build the debug app of the branch, run `appearance-basic` and `neutral-tokens-equal` (see US2); fix
      what they find.

**Checkpoint**: the person can choose the three roles.

## Phase 4: User Story 2 - Nothing else changes, stored choices survive (P1)

**Goal**: SC-001, SC-002, SC-003.
**Independent test**: the baseline of T002 against the branch build; a stored version 1 value.

- [x] T015 [US2] `scripts/e2e/scenarios/neutral-tokens-equal.test.ts`: drop the old-name mapping (the baseline of T002 uses
      today's names); every name except `secondary`, `tertiary` and their foregrounds equals the baseline to six places;
      the four brand tokens equal the layer's values of T003; add `tertiary` and the foregrounds to `NAMES`; the case "a
      tint leaves the roles alone" covers the four; new case: choosing `secondary` changes only `secondary` and its text,
      choosing `primary` changes `primary` and the ring and not `secondary`.
- [x] T016 [US2] Run the scenario of T015 against the baseline of T002 on the branch build. Expected: zero differences.
      Differences are fixed, not tolerated.
- [x] T017 [US2] Stored version 1 in the rig: the rig writes raw preferences (`set_pref` in `scripts/e2e/lib/flows.ts`). Add a
      case to `appearance-basic.test.ts` that stores the version 1 text of T006 under `appearance.theme`, reopens or
      refreshes, checks the painted primary and the selected swatch, then changes a colour and reads the stored text back
      (`storedAppearance`) as version 2.
- [x] T018 [US2] `scripts/e2e/scenarios/appearance-sync-two-devices.test.ts`: `accent` to `primary`; add `secondary` to the
      value that must reach the second device.

**Checkpoint**: nothing else moved; an old stored value keeps its colour.

## Phase 5: User Story 3 - Files of the old and the new shape (P2)

**Goal**: import reads version 1 and 2, export writes version 2.

- [x] T019 [US3] Tests first in `scripts/check-appearance-file.ts` (expected to fail until T020): the existing refusal
      table moves to the new field names (`appearance.primary`, …) for version 2; version 1 cases (a file as the old build
      wrote it, exactly the old fields) give `primary` from `accent` and the default new roles; a version 1 file with a
      `primary` field is refused with `field`; outer and inner versions that differ give `version`; version 3 gives
      `version`; the export holds version 2, the seven controls in order and never `accent`; round trip for the
      default, a custom and the tinted appearance.
- [x] T020 [US3] `src/lib/appearance/schema.ts`: `parseAppearanceFile` and `exportFile` as in
      `contracts/appearance-v2.md` (known-field lists per version, `FILE_MAX_BYTES` unchanged). Run
      `pnpm check:appearance`.
- [x] T021 [P] [US3] `src/components/settings/AppearanceFileButtons.vue` and the `settings.appearance.import.*` texts in
      both locale files: confirm they name fields generically; adapt any text that says `accent`.

**Checkpoint**: old and new files import; the export is version 2.

## Phase 6: User Story 4 - Extensions receive the two brand roles (P2)

- [x] T022 [US4] `scripts/check-extensions-host-tokens.ts`: replace `ACCENT_PRESETS` and the `control === 'accent'` test with
      the brand presets and the three brand controls (lines 8 and 69); the map has 27 entries for the default and a tinted
      appearance in both schemes; the four brand tokens are present and equal the derived values; no name is `accent` or
      `sidebar-accent`. The old assertion that no `secondary` or `tertiary` is present is reversed and fails until it is
      reversed; the new cases pass at once because T008 already derives the tokens.
- [x] T023 [US4] `src/lib/extensions/hostTokens.ts`: update the comment on `HOST_TOKEN_NAMES` (the two roles now have
      values); no code change. Run `pnpm check:extensions`.
- [x] T024 [US4] `scripts/e2e/scenarios/extension-context-tokens.test.ts`: the frame's map holds the four new entries equal
      to the host's painted values; after choosing `tertiary` the frame's `--tertiary` changes within one second and no other entry does.

**Checkpoint**: extensions get 27 values.

## Phase 7: User Story 5 - The wordmark and the check follow the roles (P3)

- [x] T025 [P] [US5] `src/pages/index.vue`: the gradient uses `from-primary to-secondary`; `src/assets/css/tailwind.css`:
      remove `--brand-from`, `--brand-to` and their `@theme` lines (and the comment above them); `grep -rn brand-from src`
      finds nothing.
- [x] T026 [US5] Tests first: `scripts/check-old-neutral-names.ts` as in `contracts/old-names-check.md`: the matcher with
      positive cases (`bg-accent`, `hover:bg-accent`, `dark:text-accent-foreground`, `bg-sidebar-accent/50`,
      `data-[state=open]:bg-accent`, `var(--accent)`) and negative cases (`to-secondary`, `bg-tertiary`, `bg-muted`,
      `accentColor`, a sentence with the word) and the scan of `src/**/*.{vue,ts,css}` that must find none. Seen failing
      on a planted `bg-accent`, then passing.
- [x] T027 [US5] `package.json`: `check:design` is `node node_modules/@haex-space/ui/scripts/check-design.js && node --test
  scripts/check-old-neutral-names.ts`; `design-check.config.json`: `"migration": false` (the colour-rule exception
      stays with its reason). Run `pnpm check:design`: zero findings, one exception used.
- [x] T028 [US5] Negative checks, recorded for the pull request: add `hover:bg-accent` to `src/components/wm/Launcher.vue`:
      `pnpm check:design` fails with that line; add `to-secondary` to it: no finding; remove both.
- [x] T029 [P] [US5] `DESIGN.md` section 2: one sentence that the three brand roles are the colours the person chooses and
      the wordmark gradient is `primary` to `secondary`.

**Checkpoint**: the host-only gradient variables are gone; the guard no longer depends on the flag.

## Phase 8: Polish and landing

- [x] T030 [P] Documentation: `specs/035-appearance-and-fields/contracts/appearance-file.md` and `token-map.md` get a short
      note "version 2 and the brand roles since spec 116" with a link; `specs/108-extension-host-tokens/spec.md` notes the
      four brand values now reach the map; `docs/plans/2026-12-03-design-system-design.md` "Rollout" step 3: 3b done.
- [x] T031 `git fetch origin main` and rebase the branch (the open refactoring pull requests edit `de.json` and
      `en.json`); resolve conflicts keeping both sides; re-run the checks after the rebase.
- [x] T032 Run `pnpm lint`, `pnpm check:appearance`, `pnpm check:extensions`, `pnpm check:settings`,
      `pnpm check:agent-actions`, `pnpm check:design`, `pnpm typecheck`, `pnpm typecheck:scripts`; rebuild the debug app and run
      `appearance-basic`, `appearance-sync-two-devices`, `extension-context-tokens`, `neutral-tokens-equal`; start the full CI
      with `gh workflow run ci.yml --ref feat/appearance-seven-controls` (the rig does not run on pull requests).
- [ ] T033 By eye (quickstart step 7): the settings page in both languages and both schemes, the three rows with their notes,
      and the start page wordmark. If it is not done, say so in the pull request.
- [x] T034 Open the pull request (title in Conventional Commits, body in English, no attribution lines as the operator
      requires); rebase-merge, never squash. The description names the dark wordmark start (0.02 lighter), the baseline
      and the results of T016, T028 and T032, and what was not done.

## Dependencies

```text
T001 → T002 → (any source edit)
T003 → T006
T004 → T005 → T006 → T007 → T008
T008 → T009/T010/T011/T012 [P] → T013 → T014
T014 → T015 → T016 → T017/T018
T007 → T019 → T020 → T021
T008 → T022 → T023 → T024
T025/T029 [P]; T026 → T027 → T028
all stories → T030 [P] → T031 → T032 → T033 → T034
```

- US1 and US2 are both P1 and share the model; US3 to US5 are independent of each other once Phase 2 is done.
- T010, T011 and T012 touch different files; T015 to T018 and T024 touch the rig only after the debug app of T014 exists.

## Implementation strategy

MVP is Phase 2 plus US1 and US2: the model, the three rows and the proof that nothing else moved. US3 (files), US4 (the
map) and US5 (gradient and guard) follow in this order because the guard needs the gradient to use `secondary` first. All
of it ships in one pull request.
