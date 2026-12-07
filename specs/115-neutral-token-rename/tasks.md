# Tasks: haex-vault moves to the renamed neutral tokens

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/check-config.md](contracts/check-config.md), [quickstart.md](quickstart.md)

**Format**: `- [ ] T### [P] [US#] description with the file`. `[P]` means a different file and no open dependency.

**Order rule (Reuse)**: every "Extended" file is changed before the code that depends on it: the appearance names
(US2) before their tests, the stylesheet before the renamed classes are checked, `hostTokens.ts` (US3) after the
appearance names.

**One change set (FR-010)**: all phases land in one pull request; the phases are an order of work, not releases.

**Where things run**: the work is in the worktree `.worktrees/neutral-rename`. It has no `node_modules`; do not link it
to another checkout's (a `pnpm add` would change that checkout). The rig needs a Linux debug build and an environment
without `EGL_PLATFORM=wayland` (unset it, `GDK_BACKEND=x11`).

## Phase 1: Setup

- [ ] T001 In `.worktrees/neutral-rename` run `corepack pnpm install` (own `node_modules`, no link). Confirm
      `pnpm check:appearance` passes on the unchanged tree.
- [ ] T002 [P] Capture the "before" values on `main`: a scratch scenario (not committed, kept in the scratchpad) that
      reads the painted colour of the neutral tokens (`background`, `card`, `popover`, `sidebar`, `muted`,
      `muted-foreground`, `secondary`, `accent`, `accent-foreground`, `sidebar-accent`, `sidebar-accent-foreground`,
      `input`, `border`, `sidebar-border`, `foreground` and the card, popover, sidebar foregrounds) with
      `document.createElement` + `background: var(--name)` + `getComputedStyle`, in `light` and `dark`
      (`settings.appearance.setColorScheme`), at the default appearance and with the component and text tints set
      (`settings.appearance.set`). Write the table as JSON to a file outside the repository (`NEUTRAL_BASELINE_FILE`).
      Build the debug app from `origin/main` for it.

## Phase 2: Foundational (blocks every story)

- [ ] T003 Spike (research R2): in a scratch copy of the tree add the layer as a pinned development dependency
      `github:haex-space/haextension#23b5d551c32220fe6483a838f199af493bea0485&path:/packages/haex-ui`, set
      `extends: ['@haex-space/ui']` in `nuxt.config.ts`, import `@haex-space/ui/assets/css/theme.css` in
      `src/assets/css/tailwind.css`, run `pnpm generate`, and run the check script from it
      against the config of T008. Record the outcome and the decision (A or fallback B) in `research.md` R2. If A fails, T004 to T006 use the fallback:
      keep `extends: github:…` with the new SHA and keep the stylesheet copy, renamed.
- [ ] T004 Move the layer in `package.json` and `pnpm-lock.yaml`: the dependency of T003 (option A), or only the SHA in
      `nuxt.config.ts` (option B). Full SHA, no branch (constitution IV).
- [ ] T005 `nuxt.config.ts`: `extends` points at the layer as decided in T003; keep `build.transpile` and `devServer`;
      rewrite the comment above `extends` (the history of the old pin's pull requests) to name the new pin and
      the layer release `ui-v0.3.0`.
- [ ] T006 `src/assets/css/tailwind.css`: import the layer's theme and point `@source` at the package's components;
      delete everything the layer provides (the `@theme` blocks, the `:root` and `.dark` colour, radius and type
      values, the base layer rule, the compact-mode block); keep what only the host has (research R3): `--brand-from`,
      `--brand-to` and their `--color-brand-*` entries, `.haex-safe-area`, `.haex-keyboard-room`, `.chat-markdown`
      rules, the dialog scroll gutter rule. First diff the host's compact-mode block against the layer's and keep any
      rule that has no counterpart.
- [ ] T007 Build check: `pnpm generate`; open `.output/public` and confirm no `Shadcn*` or `Ui*` component appears as an
      unresolved lower-case tag in the generated HTML or script (the symptom seen on 2026-12-07), and the CSS holds
      `--hover` and `--sidebar-hover`.
- [ ] T008 Create `design-check.config.json` as in `contracts/check-config.md` (themeFile, `migration: true`,
      `include: ["src/**"]`, the one colour-rule exception with its reason) and the script
      `"check:design": "node node_modules/@haex-space/ui/scripts/check-design.js"` in `package.json` (option B: the
      script `scripts/run-design-check.ts` of research R2 and `"check:design": "node scripts/run-design-check.ts"`). Run it: expect exactly 40
      `old-neutral` findings and exit 1.

**Checkpoint**: the host builds on the new layer; the check lists exactly the work of the next phases.

## Phase 3: User Story 1 - Nothing on screen changes (P1)

**Goal**: every old neutral use in `src/` is renamed by its meaning, and the painted neutrals are unchanged.

**Independent test**: `pnpm check:design` is green and the painted neutral values equal the baseline of T002.

- [ ] T009 [P] [US1] Rename `bg-accent` to `bg-hover` (and `hover:bg-accent` to `hover:bg-hover`) in
      `src/components/chat/{AgentHeader,AgentListItem,AgentSessionsPopover,ComposerSettingsDrawer,NewContactDialog,PeerListItem,SearchHits}.vue`.
- [ ] T010 [P] [US1] The same in
      `src/components/files/{FolderPicker,FolderView,OpenWithDialog,SearchResults,SpaceDonut,SyncRulesList}.vue`.
- [ ] T011 [P] [US1] The same in `src/components/passwords/{EditorDetails,FolderDialog,TagPicker}.vue` and
      `src/components/wallet/{EditorDetails,Linked}.vue`; in `TagPicker.vue` also
      `text-accent-foreground` to `text-hover-foreground`.
- [ ] T012 [P] [US1] The same in
      `src/components/wm/{AppTile,DockItem,HeaderBreadcrumb,HeaderControl,Launcher,WindowOverview}.vue` and
      `src/components/extensions/DevConsole.vue`.
- [ ] T013 [US1] Close the gaps the check cannot see: search `src/` and `scripts/` for `--accent`, `--sidebar-accent`,
      `--secondary`, `var(--accent`, `sidebar-accent`, `'accent'` and `"accent"` used as a token name, and for class
      names built from parts. Each hit is renamed by meaning, or kept with a reason if it is the appearance
      _control_ `accent` (not a token).
- [ ] T014 [US1] `pnpm check:design`: expect 0 findings, exit 0.
- [ ] T015 [US1] Measure "after": build the debug app from the branch and run the scenario of T022 with
      `NEUTRAL_BASELINE_FILE` set to the file of T002. Expect every neutral token equal to six places in both
      schemes, default and tinted (SC-001). Differences are fixed, not tolerated.
- [ ] T016 [US1] By eye (SC-003): in the built app open the chat list, the file list, the dock, the launcher and a
      menu; hover and select a row in the light and dark scheme; compare with the same screens of `main`.

**Checkpoint**: the host looks and paints as before, on the new names.

## Phase 4: User Story 2 - The tints keep working (P1)

**Goal**: the component and text tints drive the neutral tokens under the new names and never touch a brand role.

**Independent test**: with a component tint set, `muted`, `hover`, `sidebar-hover` change and `secondary`,
`tertiary`, `primary` do not.

- [ ] T017 [US2] `src/lib/appearance/tokens.ts`: in `TOKEN_CONTROL`, `DEFAULT_LIGHTNESS` (both schemes) and
      `TEXT_PAIRS`, rename `accent`, `accent-foreground`, `sidebar-accent`, `sidebar-accent-foreground` to
      `hover`, `hover-foreground`, `sidebar-hover`, `sidebar-hover-foreground`; remove `secondary` and
      `secondary-foreground` and the pairs that use them (data-model.md).
- [ ] T018 [US2] `src/lib/appearance/derive.ts` and `src/composables/useAppearance.ts`: confirm nothing else names the
      old tokens (the `accent` there is the control); adapt any hit. The brand `secondary` is written nowhere.
- [ ] T019 [P] [US2] `scripts/check-appearance.ts`, `scripts/check-appearance-file.ts`,
      `scripts/check-appearance-matrix.ts`: move the expectations to the new names; add an assertion that no derived
      token is called `secondary`, `secondary-foreground`, `accent` or `sidebar-accent`. Run `pnpm check:appearance`.
- [ ] T020 [P] [US2] `scripts/e2e/lib/appearance.ts`, `scripts/e2e/scenarios/appearance-basic.test.ts`,
      `scripts/e2e/scenarios/appearance-sync-two-devices.test.ts`: move token names (`--accent` to `--hover` and the
      like).
- [ ] T021 [US2] Check the stored appearance path: `src/lib/appearance/schema.ts` and the settings action
      (`src/lib/actions/settingsActions.ts`) keep the control names; a vault stored before this change opens with the
      same derived values (SC-006). On `main` compute the derived neutral tokens (`derive()` for light and dark, for the
      default and for one tinted appearance) once with a throw-away script and write them as literals into a new case of
      `scripts/check-appearance-file.ts`, under the new names; the test loads a stored appearance and compares. The
      values live in the test, not in a file outside the repository, so CI can run it.
- [ ] T022 [US2] New `scripts/e2e/scenarios/neutral-tokens-equal.test.ts`: in both schemes read the painted neutrals at
      the default and with a tint; assert `muted` equals `hover` at the default; assert a component tint changes
      `muted`, `hover`, `sidebar-hover` and leaves `primary`, `secondary`, `tertiary` unchanged; if
      `NEUTRAL_BASELINE_FILE` is set compare with it (mapping the old names to the new ones: `accent` to `hover`, `accent-foreground` to `hover-foreground`, `sidebar-accent` to `sidebar-hover`, `sidebar-accent-foreground` to `sidebar-hover-foreground`, and the old neutral `secondary` to `muted`; the old `secondary-foreground` is not compared, it has no successor and the host uses it nowhere).
      Without the file it still asserts the invariants, so it is a lasting scenario.

**Checkpoint**: tints and brand roles are separate; the rig proves it.

## Phase 5: User Story 3 - Extensions get the neutrals without a translation (P2)

**Goal**: the shim is gone and the map is entry for entry the same.

**Independent test**: `hostTokensOf` returns the same entries and values before and after, and the file has no rename
table.

- [ ] T023 [US3] `src/lib/extensions/hostTokens.ts`: remove `RENAMED` and `NEUTRAL_SECONDARY`; `hostTokensOf` keeps
      only the `HOST_TOKEN_NAMES.includes(name)` rule; update the comment of `HOST_TOKEN_NAMES` (the brand roles are
      listed but not derived until step 3b).
- [ ] T024 [P] [US3] `scripts/check-extensions-host-tokens.ts`: expectations on the new source names; keep the case that
      no brand `secondary` is sent as a grey; assert the sent entries.
- [ ] T025 [P] [US3] `scripts/e2e/scenarios/extension-context-tokens.test.ts`: token names.
- [ ] T026 [US3] Equality of the map (SC-004): with a scratch script, build the map for the default and for a tinted
      appearance, light and dark, with `hostTokensOf` on `main` and on the branch; the key set and the values are
      equal. Run `pnpm check:extensions`.

**Checkpoint**: extensions get the same data without a table.

## Phase 6: User Story 4 - The check keeps the old names out (P2)

**Goal**: the check runs with the other checks and catches an old name.

**Independent test**: quickstart section 1.

- [ ] T027 [US4] `.github/workflows/ci.yml`: add a step `corepack pnpm check:design` beside the other `check:*`
      steps (use the `haexmas` account to push, it has the workflow scope).
- [ ] T028 [US4] Quickstart section 1: add `hover:bg-accent` to `src/components/wm/Launcher.vue`, expect one
      `old-neutral` finding with file and line and exit 1; remove it. Remove the exception of `design-check.config.json`,
      expect 22 `colour-literal` findings; restore it. Note both results in the pull request.

**Checkpoint**: a new old name fails CI.

## Phase 7: Polish

- [ ] T029 [P] `DESIGN.md` (host root): the table row that lists `secondary`, `muted`, `accent` becomes the layer's
      roles (`muted`, `hover`, and the brand `secondary` and `tertiary`); keep it to the names, no values.
- [ ] T030 [P] `specs/108-extension-host-tokens/spec.md` and `plan.md`: replace the statements that the rename is still
      to come (a short note "done in spec 115"); `docs/plans/2026-12-03-design-system-design.md`: mark the rename of the
      host as done under "Rollout" step 3.
- [ ] T031 Run the repository's checks that touch the change (`pnpm lint`, `pnpm check:appearance`,
      `pnpm check:extensions`, `pnpm check:design`, `pnpm typecheck`) and the
      rig scenarios `appearance-basic`, `appearance-sync-two-devices`, `extension-context-tokens`,
      `neutral-tokens-equal`. Start the full CI on the branch (`gh workflow run ci.yml --ref feat/neutral-rename`),
      because the rig does not run on pull requests.
- [ ] T032 Open the pull request; rebase-merge it (the constitution forbids squash); commits are Conventional Commits.
      Tick the tasks, note the `migration` decision (FR-007) and the T028 results in the description.

## Dependencies

```text
T001 → T002 (T002 builds from main, independent of the tree)
T001 → T003 → T004 → T005 → T006 → T007 → T008
T008 → T009..T012 [P] → T013 → T014
T017 → T018 → T019/T020 [P] → T021 → T022
T017 → T023 → T024/T025 [P] → T026
T014, T022 → T015 → T016
T008 → T027 → T028
T016, T026, T028 → T029/T030 [P] → T031 → T032
```

US1 and US2 are both P1 and are done in the order above (the names of US2 are the source of the names of US1);
US3 follows US2; US4 can start once T008 exists.

## Parallel opportunities

- T002 (the "before" values on `main`) runs while T003 to T008 are done.
- T009 to T012 touch different files.
- T019/T020 and T024/T025 touch different files.
- T029 and T030 are documents.

## Implementation strategy

MVP is Phase 2 plus US1 plus US2: the host on the new layer with the rename and the tints, measured equal. US3 removes
the shim, US4 adds the guard; they are small and ship in the same change set (FR-010). Stop and report if T003 fails
(the fallback changes T004 to T006), or if T015 finds a difference (a renamed place changed colour).
