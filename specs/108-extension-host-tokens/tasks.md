# Tasks: The host tells extensions the colours (design system, step 2)

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/context.md](contracts/context.md), [quickstart.md](quickstart.md)

**Where**: stage A is in this repository (haex-vault), stage B in `haex-space/vault-sdk`, stage C by hand. Paths are
relative to the repository named by the stage.

**Tests**: required (the constitution asks for tests with a behavior change). Written first and seen to fail; Rust tests
live in `*_tests.rs` files next to the module, never inline; the frontend tests are `node --test` checks in `scripts/`.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Format every touched Markdown, JSON and TypeScript file with prettier from the worktree's own directory before
committing; commits are Conventional Commits, English, short, no tool attribution lines. A pull request merges with
rebase-merge or a merge commit, never squash. Cargo builds run in the memory-limited scope with the debug-reducing
variables of the quickstart; ask before raising the limit.

**Stories** (spec.md): US1 a changed colour reaches the open extension · US2 a later extension has the colours from its
first moment · US3 the extension shows the same colours as haex-vault · US4 the SDK carries the data · US5 a
third-party extension is not affected.

## Pull requests (plan.md, "Stages")

| PR  | Tasks     | Delivers                                                        |
| --- | --------- | --------------------------------------------------------------- |
| A   | T001-T019 | The host: Rust context, command parameter, map, throttle, watch |
| B   | T020-T026 | `ApplicationContext.tokens` in `haex-space/vault-sdk`           |
| C   | T027-T028 | End to end by hand, recorded in this spec                       |
| H   | T029-T030 | This spec's documents, tasks ticked                             |

A and B are independent. C needs both and step 1 (haextension#194 to #197).

---

## Phase 1: Setup (stage A)

- [x] T001 In the haex-vault checkout fetch and create a worktree for stage A:
      `git worktree add .worktrees/108-host-context-tokens -b feat/108-host-context-tokens --no-track origin/main`
      (first check that `git log origin/main..HEAD` is empty in the checkout you start from). Work in it from now on.
- [x] T002 Record the gates in the pull request description: `pnpm check:extensions`, `pnpm check:appearance`, all other
      `pnpm check:*` (the composable runs in the Node sandbox checks), `pnpm typecheck`, `pnpm typecheck:scripts`,
      `prettier --check .` from the worktree's directory, and the Rust test and clippy commands of the quickstart.

---

## Phase 2: Foundational - the Rust context (blocks the frontend, which sends a required parameter)

**Goal**: the host stores, bounds and forwards a token map with scheme and language; a frame gets it when it asks and in
every change event.

**Independent Test**: `cargo test --lib extensions::` with the new tests (quickstart 1).

- [x] T003 [P] Write `src-tauri/src/extensions/host_tests.rs` first and register it in
      `src-tauri/src/extensions/mod.rs` like `capabilities_tests`: `set_context` stores a map and `context()` returns it;
      the same theme, locale and map again returns `false`; a changed map alone returns `true`; a changed theme with
      the same map returns `true`; an entry with a key outside `^--[a-z0-9][a-z0-9-]{0,47}$`, with an empty value, a
      value over 120 characters or a character outside `[A-Za-z0-9 .,%/()#+-]` is dropped and the rest stays; more
      than 64 valid entries keep the first 64 by name; an empty map is valid and replaces a stored one. See it fail.
- [x] T004 In `src-tauri/src/extensions/host.rs` give `HostContext` a field
      `tokens: BTreeMap<String, String>` (`Default` empty) and change `ExtensionHost::set_context` to
      `set_context(theme, locale, tokens: &BTreeMap<String, String>)`; sanitise as T003 lists in one private function
      and keep the existing theme mapping. Make T003 pass.
- [x] T005 [P] In `src-tauri/src/extensions/bridge/dispatch_tests.rs` extend
      `context_and_info_describe_haex_and_the_calling_extension_only`: with no map set `extension_context_get` has
      `tokens` equal to `{}`, with a map set it returns it; adapt the two existing `set_context` calls to the new
      signature. See it fail.
- [x] T006 In `src-tauri/src/extensions/bridge/methods.rs` add `"tokens"` (an object, `{}` when empty) to `context_of`
      and update the two doc comments that list the fields. Make T005 pass.
- [x] T007 In `src-tauri/src/extensions/commands/frames.rs` give `extension_host_context_set` the parameter
      `tokens: BTreeMap<String, String>` (required), pass it to `set_context`, and update the command's and the
      event's doc comments. The event still carries `context_of(&host, device)`, so every open frame gets the map.
- [x] T008 [P] Check that no bridge method lets a frame set the context: in the allowlist tests of
      `src-tauri/src/extensions/bridge/` assert that `extension_host_context_set` is not an allowed method (add the
      assertion if the existing tests do not cover it) (FR-011, SC-007).
- [x] T009 [P] In `specs/017-extension-host/contracts/tauri-commands.md` (the line of `extension_host_context_set`)
      add the `tokens` parameter and the new field of the context, pointing at
      [contracts/context.md](contracts/context.md).
- [x] T010 Run the Rust tests of the quickstart and `cargo clippy --tests` in the limited scope; fix what they report in
      the files this stage touched.

**Checkpoint**: a frame asking for its context gets `tokens` (empty until the frontend sends one).

---

## Phase 3: User Story 3 - The extension shows the same colours as haex-vault (Priority: P1)

**Goal**: the map is built from the values the appearance code already derived, with the one translation of FR-016,
and nothing else.

**Independent Test**: `pnpm check:extensions` (quickstart 2).

- [x] T011 [P] [US3] Write `scripts/check-extensions-host-tokens.ts` first (`node --test`, relative `.ts` imports, no
      DOM): `HOST_TOKEN_NAMES` equals the 27 names of spec 107's `contracts/theme.md` (written out in the test, with
      the commit of that contract in a comment); for the defaults, every preset and a very light and a very dark custom
      accent, in both schemes, `hostTokensOf(derive(...).tokens)` has exactly the 23 names of research R2, each name
      is in `HOST_TOKEN_NAMES`, each key starts with `--`, each value equals the derived value of its source token
      (`accent` for `hover` and so on) and starts with `oklch(`; no key is `--secondary`, `--secondary-foreground`,
      `--tertiary`, `--tertiary-foreground`, `--accent`, `--accent-foreground`, `--sidebar-accent` or
      `--sidebar-accent-foreground`; `null` gives `{}`; there is no second call of `derive` in `hostTokens.ts` (read the
      source and assert). See it fail.
- [x] T012 [US3] Create `src/lib/extensions/hostTokens.ts` with `HOST_TOKEN_NAMES`, the translation table of research R2
      and `hostTokensOf(tokens: Record<TokenName, string> | null): Record<string, string>`; relative imports with the
      `.ts` extension like `src/lib/appearance/`. Make T011 pass.
- [x] T013 [P] [US1] Add to the same check file the tests of `throttleLatest(fn, ms)` with fake time: the first call
      runs at once; calls inside the interval run once at its end with the last arguments; a quiet period afterwards
      runs the next call at once; no call is lost, the last value always runs; 50 calls in 1 second run at most 11
      times (SC-004). See it fail.
- [x] T014 [US1] Create `src/lib/extensions/throttleLatest.ts` (pure, the timer functions injectable for the test).
      Make T013 pass.

**Checkpoint**: the map and the throttle exist and are tested without DOM.

---

## Phase 4: User Stories 1, 2 - Sending (Priority: P1)

**Goal**: haex-vault's window sends scheme, language and map in one call whenever any of them changes; a frame that
starts later gets them in its first context.

**Independent Test**: quickstart 3.

- [x] T015 [US1] In `src/composables/useExtensionHost.ts` read `useAppearance().tokens`, build the map with
      `hostTokensOf` in a `computed`, and replace the watch on `[scheme, locale]` by one on
      `[scheme, locale, map]` (`immediate: true`) that calls `extension_host_context_set` with
      `{ theme, locale, tokens }` through `throttleLatest(…, 100)`; keep the error logging. Update the doc comment of
      the composable (it reports the colours too).
- [x] T016 [US2] Check by reading the order of events that a frame opened after a settled change asks
      `extension_context_get` and gets the stored map (Rust stores before it looks for frames). For a request during a
      pending throttle update, verify that the answer may contain the last committed map, then the latest coalesced
      context-change event follows the initial response and replaces it without regression. Also verify that
      `clear()` of the appearance (map `{}`) reaches frames as `tokens: {}` (research R8); add cases to
      `src-tauri/src/extensions/host_tests.rs` if not covered.
- [x] T017 Run every gate of T002: all `pnpm check:*`, `pnpm typecheck`, `pnpm typecheck:scripts`,
      `prettier --check .` from the worktree's directory, then the Rust tests and clippy again.
- [x] T018 Hand check in `tauri dev` (quickstart 1 and 3): log an open extension's `context`; change the accent, drag a
      control for 5 seconds, switch the scheme, reset. Write down what you saw; do not claim more than you ran.
      Done as the end-to-end scenario `extension-context-tokens` (2026-12-04, debug build of `main` at
      `faaca5b65`, passed): the probe's context carries the map from the start with the values the host shows,
      an accent change, a scheme change and a reset reach it, a burst of eight changes ends on the last value.
      Not covered: the 10-per-second bound (the fake-clock check covers it) and a run against a build without the
      field.
- [x] T019 Open pull request A in haex-vault citing this spec, with the gates of T002 and the hand check; state that the
      end to end check (SC-001) waits for stage C.

**Checkpoint**: US1 to US3 and US5 work on the host side; the plugin of the layer receives the map once an extension
runs it.

---

## Phase 5: User Story 4 - The SDK carries the data (Priority: P2, stage B, repository `haex-space/vault-sdk`)

**Goal**: `ApplicationContext.tokens` as an optional flat string map, data only.

**Independent Test**: `pnpm typecheck && pnpm test` in the SDK (quickstart 4).

- [x] T020 In the SDK checkout fetch and create a worktree:
      `git worktree add .worktrees/application-context-tokens -b feat/application-context-tokens --no-track origin/main`
      (the local clone was 51 commits behind `origin/main` when this was written; do not start from it).
- [x] T021 [US4] That repository's constitution requires the speckit workflow for a primary landing: write a short spec
      there (`/speckit-specify` with this spec's FR-012 and FR-013 as input, then plan and tasks), keeping it to the
      one field.
- [x] T022 [P] [US4] Write the test in `src/__tests__/types.test.ts` first: an `ApplicationContext` without `tokens` is
      valid, one with a flat string map is valid, a value that is not a string is a type error (a `@ts-expect-error`
      case); and a `context:changed` event with `tokens` replaces the client's context and notifies its subscribers
      (extend the existing event test if there is one). See it fail.
- [x] T023 [US4] Add `tokens?: Record<string, string>` with the doc comment of contracts/context.md to
      `ApplicationContext` in `src/types.ts`; nothing else in the client changes (research R6). Make T022 pass; run
      `pnpm typecheck`, `pnpm test`, `pnpm lint`.
- [x] T024 [P] [US4] Mention the field next to `theme` and `locale` in the SDK's README or docs where the context is
      described.
- [x] T025 Open pull request B in `haex-space/vault-sdk` with a `feat(types):` commit (release-please makes the minor
      version); state that it only adds an optional field.
- [x] T026 After the release, note the version in this spec (plan.md, Summary) as the one the extensions of step 4 move
      to.

---

## Phase 6: End to end (stage C, by hand)

- [ ] T027 [US1] [US2] [US5] With step 1 merged and an extension that extends the layer and runs on an SDK with the
      field (haex-notes after step 4, or a scratch extension): quickstart 5. Change the accent: the extension's
      main-action colour changes within a second without a reload; reload the tab: no jump from the default; reset the
      appearance: the extension returns to the defaults; run an extension on an SDK from before the field: it works
      unchanged (US5, SC-005).
- [ ] T028 Write the result of T027 into this spec (a "Verified" note in `quickstart.md` with date and what was run).

---

## Phase 7: Polish and documents

- [x] T029 After A and B merged, put the merge commits into this spec (the Constitution IV row of `plan.md`:
      `haex-space/vault-sdk@<sha>` and the haex-vault commit) and tick the tasks.
- [x] T030 Open the pull request for this spec's documents (this directory) from branch `docs/108-host-tokens`: before
      pushing, `git fetch` and check `git log origin/main..HEAD`; use the `gh` account that haex-vault's remote needs and fall
      back to `gh api` if `gh pr create` fails on GraphQL.

---

## Dependencies and order

- Phase 1 → Phase 2 → Phase 3 → Phase 4 → pull request A. Within a phase the tests come first.
- Phase 5 (stage B) is independent of stage A and can run in parallel; it is in another repository.
- Phase 6 needs A, B and step 1; Phase 7 needs A and B.
- T030 (the documents) comes first in time: the implementation pull requests cite the merged spec.

## Parallel examples

```text
After T004:   T005 ∥ T008 ∥ T009, then T006, T007
Phase 3:      T011 ∥ T013 (tests), then T012 ∥ T014
Stage B:      T022 ∥ T024, independent of stage A
```

## Implementation strategy

- **MVP**: pull request A. After it a frame receives the map; the plugin of the layer applies it in any extension that
  extends the layer, even on an SDK without the type.
- **Then** B (types for authors) and C (the end to end proof). Nothing in A depends on B.
- A pull request stays green alone: A changes the command and its only caller together; B adds an optional field.
