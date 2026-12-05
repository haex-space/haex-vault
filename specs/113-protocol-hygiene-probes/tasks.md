# Tasks: Protocol-hygiene probes for local models

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/model-checks.md](contracts/model-checks.md), [quickstart.md](quickstart.md)

**Where**: all in this repository (haex-vault). Paths are relative to the repository root.

**Tests**: required (the constitution asks for tests with a behavior change, and FR-008 makes the verdicts testable without
a model). Written first and seen to fail. Rust tests live in `*_tests.rs` files next to the module, never inline; frontend
checks are `node --test` files under `scripts/`.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open task.
Run every tool through `nix develop --command ...` from the checkout you work in; cargo through
`scripts/with-nix-host-bridge.sh`. Format every touched Markdown, JSON and TypeScript file with prettier before committing.
Commits are Conventional Commits, English, short, with no tool attribution lines. A pull request merges with rebase-merge or
a merge commit, never squash. Each pull request is its own topic branch in its own worktree. No touched file may end over 500
lines, except `src-tauri/src/chat/model_loading.rs` (925 lines, carries a documented exception): it gets the call and the
phase variant and nothing else (T019). Split `src-tauri/src/identity/migrations.rs` and `src/composables/useChat.ts`
before editing them so the resulting touched files remain under 500 lines. Before authoring any new named function, struct
or component, run
`graphify query "<intent>"` and use or extend what it finds (plan, Constitution Check); note the candidates in the PR.

**Stories** (spec.md): US1 a leaking tool call is found before the person meets it (P1) · US2 thinking stays out of the
answer (P1) · US3 a tool result gets an answer (P2) · US4 the person and the maintainer see what was found (P2) · US5 speed
is recorded (P3).

## Pull requests

| PR  | Tasks     | Delivers                                                                                              |
| --- | --------- | ----------------------------------------------------------------------------------------------------- |
| A   | T001-T025 | Markup, table, store, the gate with its status line and Skip, the tool-call check, the log line (US1) |
| B   | T026-T036 | The thinking checks (US2), the round trip (US3), the measurement and the token caps                   |
| C   | T037-T044 | Results page, picker hint, run again (US4), the speed figure (US5)                                    |
| D   | T045-T049 | Spec 112 line, line-count and lint close-out, quickstart walk-through, glossary term                  |

A is first: the gate is what makes any check run, and it ships with the tool-call check so no code lands dead. B and C each
need A; C does not need B (a model with only the tool check still has results to show). D needs A to C.

## Phase 1: Setup

- [x] T001 (approved by the operator, 2026-12-05: widen `ask`) Send the proposal of the plan (Constitution Check, "Proposal (extend…)") to the operator and wait for the answer:
      widen `Answer` and `ask` in `src-tauri/src/chat/eval/runner.rs` (thinking text, `completion_tokens`, `total_ms`,
      `pub(crate)`). Do not edit that file before the answer. If it is refused, T013 becomes a local drain in
      `src-tauri/src/chat/model_checks/mod.rs` with a `ponytail:` comment naming the duplicate in `chat/eval/runner.rs` and
      `chat/compact/summarize.rs`.
- [ ] T002 Run `graphify query` for each new artifact (the drain, the schema check, the template look, the markup list, the
      managed state, the store functions) from the checkout, record the candidates and the decision per artifact in the PR
      description of A; the plan's table is the starting point.
- [ ] T003 `git fetch` and list the migrations in `src-tauri/src/identity/` on `origin/main`; use the next free number for the
      table. If it is not `0074`, update the number in plan.md, research.md R6, data-model.md and this file in the same PR.
- [ ] T004 Create the topic branch and worktree for PR A (`feat/113-model-checks-gate`).

## Phase 2: Foundational (blocks every story)

- [ ] T005 [P] Test first: `src-tauri/src/llm/llamacpp/formats/formats_tests.rs` gets tests for `leftover_markup`: each of the
      three formats' `marker()` and `stray_markers()` is found as kind `Tool` unless it overlaps a thinking tag, each
      `thinking()` tag is found as kind `Thinking` (which wins on overlap), a clean answer returns `None`, text with another
      family's marker is found; and a test that pins a digest of every declared
      marker (research R5) next to `OUTPUT_SUPPORT_VERSION`. Seen to fail.
- [ ] T006 Add `leftover_markup`, `Leftover { kind, marker }`, `LeftoverKind` and `OUTPUT_SUPPORT_VERSION` (= 1, with the
      `ponytail:` comment of research R5) to `src-tauri/src/llm/llamacpp/formats/mod.rs`, derived from `FORMATS`; declare
      the Qwen XML and Hermes stray fragments in their formats and ensure `parse` removes them from returned content.
- [ ] T007 [P] Test first: `src-tauri/src/identity/migrations_model_checks_tests.rs` asserts the table `model_checks` exists
      after all migrations with the columns, foreign key to `known_devices`, and primary key
      `(vault_device_uuid, model_id, check_name)` of data-model.md. Seen to fail.
- [ ] T008 Split `src-tauri/src/identity/migrations.rs` by migration group into modules under 500 lines, then add
      `src-tauri/src/identity/migrations_model_checks.rs` (`CREATE TABLE model_checks …`) and register it under the number
      of T003, including the schema-version doc comment in the new module.
- [ ] T009 [P] Test first: `src-tauri/src/chat/model_checks/store_tests.rs`: a row holds only for the current device UUID, the
      hash of the file actually loaded and both versions and is stale when any of those changes; verify an override load with
      a `NULL` registry hash uses the loaded file's hash without changing the registry; the missing checks are the expected ones
      without a holding row; `write_row` writes one check's row in its own transaction and replaces by
      `(vault_device_uuid, model_id, check_name)`; a failed row leaves the
      `capabilities` (`tool_use`) of the model's row untouched (FR-011); the report carries `stale`, `missing`, `hasFinding`
      and the aggregate speed (`1000 * tokens / milliseconds` over the latest holding row for each check, absent without data
      or when summed duration is zero). Seen to fail.
- [ ] T010 Add `src-tauri/src/chat/model_checks/store.rs` with `Check`, `Status`, `FailureKind` (serde snake_case, `ts-rs`
      derive), the row type, and the functions of T009, using the database access the other stores use
      (`src-tauri/src/storage/models.rs` is the pattern). Register `mod model_checks;` in `src-tauri/src/chat/mod.rs`.
- [ ] T011 [P] Test first: `src-tauri/src/llm/llamacpp/adapter_tests.rs` asserts `output_format()` returns the detected
      format's name for a model with a known template and `None` for the default adapter. Seen to fail.
- [ ] T012 Add `ProviderAdapter::output_format(&self) -> Option<&'static str>` (default `None`) in
      `src-tauri/src/adapters/mod.rs` and its llama.cpp implementation in `src-tauri/src/llm/llamacpp/adapter.rs`
      (`ChatFormat::name()`).
- [ ] T013 After T001 is answered: widen `Answer` and `ask` in `src-tauri/src/chat/eval/runner.rs` as proposed. The existing
      tests in `src-tauri/src/chat/eval/runner_tests.rs` stay green unchanged.

**Checkpoint**: markup, table, store, adapter hook and the drain exist and are tested; nothing runs them yet.

## Phase 3: User Story 1 - A leaking tool call is found before the person meets it (Priority: P1) MVP

**Goal**: A model that is new or changed is checked once before it is offered; the person sees why it waits, can skip, and a
leaked or lost tool call is found with its kind.

**Independent Test**: The verdict tests with recorded outputs (no model), and the gate tests with the scripted adapter of
`src-tauri/src/chat/eval/testing.rs`; in the app, quickstart steps 1 to 3 and 5.

- [ ] T014 [P] [US1] Fixtures in `src-tauri/src/chat/model_checks/fixtures/{hermes,qwen_xml,gemma4}/`: for each format a clean
      call, a call left as text (including wrapper-free Qwen function/parameter tags and closing fragments), a plain-words answer,
      and a call of another tool or with an input the schema rejects; the
      first line of each file holds the expected `# status kind` (quickstart, "Add a recorded output"). They are written from
      `specs/070-llama-cpp-engine/contracts/tool-call-formats.md` and marked `# synthetic`; T036 replaces them with recorded
      outputs.
- [ ] T015 [P] [US1] Test first: `src-tauri/src/chat/model_checks/verdict_tests.rs`: every fixture of T014 is pushed through the
      engine's output parser and the tool-check verdict and equals its header; the precedence of research R8 (error, markup,
      no call, not valid, passed) holds for a table of cases. Seen to fail.
- [ ] T016 [US1] Add `src-tauri/src/chat/model_checks/verdict.rs` with the tool-check verdict over the drained answer, using
      `leftover_markup` (T006) and `valid_against` (`src-tauri/src/chat/eval/scoring.rs`).
- [ ] T017 [US1] Test first: `src-tauri/src/chat/model_checks/mod_tests.rs` with the scripted adapter: (a) every check holds, so
      the gate does nothing and reports no phase; (b) a missing check runs and its row is written as soon as that check finishes;
      (c) a template that ignores tools writes the tool check as `skipped`; (d) dropping the run (what the vault's gate does on
      close) writes nothing for the unfinished check and keeps the finished ones; (e) the skip token cancels the request in
      flight, keeps the finished ones and returns, and the load goes on;
      (f) the 90-second per-check deadline writes `error`, while the shared run deadline leaves the unfinished check unwritten;
      (g) a stream error is `error`, written, and not run again. Seen to fail.
- [ ] T018 [US1] Add `src-tauri/src/chat/model_checks/requests.rs` (the fixed text, example tool and caps of each check, research
      R4 provisional; the tool check now) and `src-tauri/src/chat/model_checks/mod.rs`: `CHECK_SUITE_VERSION` (= 1),
      `ModelCheckState` (the skip token), and the gate function: reads the missing checks (T010), runs them in order under one
      120 s deadline with the `Sampling::Deterministic` request through `ask` (T013), gives each request a 90 s deadline,
      does not start a check with less than 4 s left, writes each row the moment it completes (including timeout as `error`),
      emits `model-checks-updated`.
- [ ] T019 [US1] Split `src/composables/useChat.ts` into focused composables so touched files remain under 500 lines. In
      `src-tauri/src/chat/model_loading.rs` add `LoadPhase::Checking` (wire `checking`) and one call of the gate before the
      existing `cancelled(cancel) || superseded(...)` check that precedes the `match mode` block (so that check still runs
      after the checks), when the local model has missing check results, publishing the phase through the existing
      `publish_load_phase`. The load
      has no cancel token and holds the engine exclusively (research R1), so the gate needs no cancel path besides T020.
      Nothing else changes in this file; update its header line count.
- [ ] T020 [US1] Add `src-tauri/src/chat/model_checks/commands.rs` with `skip_model_checks`, `.manage(ModelCheckState::default())`
      and the command registration in `src-tauri/src/lib.rs` (a guardrail command: not an agent action, ADR 0006).
- [ ] T021 [P] [US1] Add `EVENT_MODEL_CHECKS_UPDATED` (`model-checks-updated`) beside `EVENT_MODEL_TOOL_USE_UPDATED` in
      `src-tauri/src/chat/events.rs`, with its test in `src-tauri/src/chat/events_tests.rs`.
- [ ] T022 [P] [US1] Test first: `scripts/check-model-checks.ts` (node --test): the phase `checking` gives the label key
      `chat.loading.checking` and shows the Skip control; every other phase does not show it. Seen to fail.
- [ ] T023 [US1] Frontend: add `'checking'` to `ModelLoadPhase` and a `skipModelChecks` invoke in the composable extracted
      from `src/composables/useChat.ts`; the label in `src/stores/models.ts` (`loadingLabel`); the Skip button in
      `src/components/chat/StatusBanners.vue`; `chat.loading.checking` and `chat.loading.skipChecks` in
      `src/i18n/locales/en.json` and `de.json`.
- [ ] T024 [US1] Log one line per finished check and one per early end through the diagnostic log (contracts, "Log line"), in
      `src-tauri/src/chat/model_checks/mod.rs`, with a test in `mod_tests.rs` that the line holds the marker and no answer text
      (SC-006).
- [ ] T025 [US1] Manual check with a real model (quickstart steps 1 to 3 and the initial-run part of step 5): the status line shows `checking`, the field is
      held, picking another model or unloading is refused with the existing in-progress message while the checks run, Skip
      offers the model at once, a later load runs missing checks, a fully completed model load waits for nothing, and an
      api-key model shows no `checking`
      phase (FR-016). Measure how long Skip takes while a request is in flight (SC-003 asks for under one second; if the engine
      does not stop at once when the stream is dropped, stop and tell the operator before T020 ships) and note the time of
      the tool check on a CPU. Note the results in the PR description of A.

**Checkpoint**: US1 is shippable alone: a first load is checked, the person knows why it waits and can skip.

## Phase 4: User Story 2 - Thinking stays out of the answer (Priority: P1)

**Goal**: The two thinking checks run for a model whose template toggles thinking and are skipped otherwise.

**Independent Test**: Verdict tests with recorded thinking outputs; the template probe tests; gate test (Fixed means both
`skipped`).

- [ ] T026 [P] [US2] Fixtures for `thinking_off` and `thinking_on` per format (clean answer and answer containing a thinking
      marker) in `src-tauri/src/chat/model_checks/fixtures/`, headers as T014, marked `# synthetic`.
- [ ] T027 [US2] Tests first: `decide_thinking` in `src-tauri/src/llm/probe_tests.rs` (renderings differ is `Toggles`, equal is
      `Fixed`, a render error is `Inconclusive`); thinking verdict cases in `verdict_tests.rs` (recognized marker in the answer fails with
      the leak kind, an empty answer from the token cap passes); a gate test in `mod_tests.rs` that `Fixed` and `Inconclusive`
      write both thinking checks as `skipped` and `Toggles` runs both. Seen to fail.
- [ ] T028 [US2] Add `ThinkingTemplateProbe` to `src-tauri/src/adapters/types.rs`, `ProviderAdapter::probe_thinking_template`
      (default `Inconclusive`) in `src-tauri/src/adapters/mod.rs`, `decide_thinking` beside `decide` in
      `src-tauri/src/llm/probe.rs`, the llama.cpp implementation (render the template with `enable_thinking` false and true) in
      `src-tauri/src/llm/llamacpp/adapter.rs`, and a `thinking_probe` field on `Scripted` in
      `src-tauri/src/chat/eval/testing.rs`.
- [ ] T029 [US2] Add `thinking_off` and `thinking_on` to `Check`, their fixed text and caps, and their verdicts
      (`src-tauri/src/chat/model_checks/requests.rs`, `verdict.rs`, `mod.rs`).

## Phase 5: User Story 3 - A tool result gets an answer (Priority: P2)

**Goal**: The round-trip check fails when the answer after a tool result is empty, another call, or holds markup.

**Independent Test**: Verdict tests with recorded second-step outputs; gate test.

- [ ] T030 [P] [US3] Fixtures for `tool_round_trip` per format (clean answer, empty, another call, markup) in
      `src-tauri/src/chat/model_checks/fixtures/`, headers as T014, marked `# synthetic`.
- [ ] T031 [US3] Tests first: round-trip verdict cases in `src-tauri/src/chat/model_checks/verdict_tests.rs` and a gate case that
      the request carries the user message, then `ChatRole::ToolCall`, then `ChatRole::ToolResult`. Seen to fail.
- [ ] T032 [US3] Add `tool_round_trip` to `Check`, its history (user message, `ChatRole::ToolCall`, `ChatRole::ToolResult`), its
      caps and its verdict in `src-tauri/src/chat/model_checks/requests.rs`, `mod.rs` and `verdict.rs`.

## Phase 6: Measure before the caps ship (PR B)

- [ ] T033 Add `src-tauri/src/chat/model_checks/measure_tests.rs`, an `#[ignore]` test that loads the GGUF named by
      `HAEX_MODEL_CHECK_GGUF`, runs the four checks and prints status, tokens and milliseconds per check and the total
      (quickstart, "Measure a real model").
- [ ] T034 Run it on a CPU-only build with Qwen3-4B (and on the dev machine's GPU for comparison), twice on the same file and
      compare the statuses and kinds (SC-004); write the numbers in `specs/113-protocol-hygiene-probes/measurement.md`.
- [ ] T035 Set the token caps and the budget in `src-tauri/src/chat/model_checks/mod.rs` from the measurement so the run fits
      FR-015 and SC-002; if it does not fit, say so in the PR and propose the smaller set to the operator before merging.
- [ ] T036 Replace the synthetic fixtures of T014, T026 and T030 with outputs recorded from the real models used in T034 for as
      many of the three formats as can be loaded here; keep a synthetic one only where no model is available, marked as such.

## Phase 7: User Story 4 - The person and the maintainer see what was found (Priority: P2)

**Goal**: The model's settings page lists each check; a failed check marks the model in the picker; the person can run the
checks again.

**Independent Test**: Load a model with a known leak (a scripted result written to the table in a test vault); the settings
      section shows the failed check and kind, the picker shows the hint, "Run again" repeats every check and preserves old
      rows for checks that do not finish.

- [ ] T037 [P] [US4] Tests first: `src-tauri/src/chat/model_checks/commands_tests.rs`: `list_model_check_results` returns one report
      per model with rows for the current device UUID, never another device's result; `hasFinding` only for a holding failed
      row, `stale` for a changed loaded-file hash; override load with `models.file_sha256 = NULL` uses the actual loaded hash;
      `rerun_model_checks` loads an inactive model through normal activation, runs all four checks, preserves old rows until
      replacement results finish, emits the event for written rows, and is refused while a turn runs. Seen to fail.
- [ ] T038 [US4] Add `list_model_check_results` and `rerun_model_checks` to `src-tauri/src/chat/model_checks/commands.rs`
      (load through normal settings activation if inactive, reload if already active, research R9), register them in `src-tauri/src/lib.rs`, and
      generate the `ts-rs` bindings (`ModelCheckReport`, `CheckResult`) the way the repo does for the other bindings.
- [ ] T039 [P] [US4] Tests first in `scripts/check-model-checks.ts`: the hint shows for a model with `hasFinding` and not for
      skipped, not-finished or error results; each failure kind maps to a sentence key. Seen to fail.
- [ ] T040 [P] [US4] Frontend store: findings and the `model-checks-updated` listener in `src/stores/models.ts` and
      `src/composables/useModels.ts` (beside `model-tool-use-updated`); the passive hint in
      `src/components/chat/ModelSelection.vue` that opens the model's settings; `chat.model.checkFailed` in both locales.
- [ ] T041 [P] [US4] New `src/components/settings/ModelChecks.vue`, shown in `src/components/settings/InstalledModels.vue`: each
      check with status, kind, one plain sentence of what it means for the chat (spec US4), stale and not-finished states, and
      the "Run again" button; the sentences and labels in `en.json` and `de.json`. A new component keeps
      `InstalledModels.vue` from growing past 500 lines.
- [ ] T042 [US4] Manual check: quickstart steps 4 and 6 with a model whose result is failed (write the row by hand in a dev
      vault): the hint, the section, "Run again" reloading the model. Note it in the PR of C.

## Phase 8: User Story 5 - Speed is recorded (Priority: P3)

- [ ] T043 [P] [US5] Test first in `scripts/check-model-checks.ts`: the speed shows as a rounded tokens-per-second figure with the
      note "one measurement on this device", and is absent when the report has none. Seen to fail.
- [ ] T044 [US5] Show `tokensPerSecond` in `src/components/settings/ModelChecks.vue` with its note in both locales (the figure is
      already derived by the store, T010).

## Phase 9: Close-out (PR D)

- [ ] T045 Spec 112: add the kind `model-checks` (clearable, `model_checks` rows scoped to `vault_device_uuid`, reason "the checks run again at the next
      load of each model") to the classification table in `specs/112-device-local-data/data-model.md`, and to the registry of
      the `local_data` module in the same pull request when that module exists (research R7).
- [ ] T046 Check every touched file stays under 500 lines (`wc -l`), except `src-tauri/src/chat/model_loading.rs`; run
      `cargo fmt`, `cargo clippy` on the touched modules (compare with the baseline of `main` for the known `generator/*.rs`
      findings), `cargo test -p haex model_checks`, `cargo test -p haex formats`, `node --test scripts/check-model-checks.ts`, and prettier on every
      touched Markdown, JSON and TypeScript file.
- [ ] T047 Walk through [quickstart.md](quickstart.md) on a real model on Linux; repeat steps 1 to 3 on Android if a device is at
      hand and note what was not tried.
- [ ] T048 Set the status of spec.md to "Implemented" with the measured numbers of `measurement.md` in SC-002's note.
- [ ] T049 Add the term **Model check** (and its result) to `CONTEXT.md` beside the model entries, saying that it reads the
      output format of a loaded model and is not the tool-use self-test of spec 032.

## Dependencies

```text
T001 ──▶ T013 ──▶ T018 ──▶ T019 ──▶ US1 done ──┬──▶ US2 (T026-T029) ──▶ measure (T033-T036)
T003 ──▶ T008                                  ├──▶ US3 (T030-T032) ──▶ measure
T005 ──▶ T006 ──▶ T016, T029                   └──▶ US4 (T037-T042) ──▶ US5 (T043-T044) ──▶ close-out
T007 ──▶ T008 ──▶ T010 ──▶ T018, T037
```

US2 and US3 both extend `Check`, `verdict.rs` and `mod.rs`: do them one after the other, not in parallel. US4 needs only
the table and the gate (A), not US2 or US3.

## Parallel examples

- Foundational: T005, T007, T009 and T011 are four different test files and can be written at once; T006, T008, T010 and T012
  follow their tests.
- US1: T014 (fixtures), T021 (event) and T022 (frontend test) touch different files and run beside the verdict work.
- US4: T037 (Rust test), T039 (script test), T040 and T041 (two Vue files) run in parallel after T038's types exist.

## Implementation strategy

MVP is PR A (US1): the gate, the status line, Skip and the tool-call check. It delivers the behaviour the operator asked for
(a model is checked before first use, the wait is visible and skippable) with the check that catches the leak the self-test
cannot see. B adds the other two checks and the measurement that sets the caps; do not ship B's caps unmeasured. C makes the
findings visible; until C a failed check is only in the diagnostic log (SC-005 is already met there). D is bookkeeping across
specs. Stop and ask the operator at T001 (before the first edit of `chat/eval/runner.rs`) and at T035 if the run does not fit
two minutes.
