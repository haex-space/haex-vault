# Implementation Plan: Protocol-hygiene probes for local models

**Branch**: `docs/113-protocol-hygiene-probes` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/113-protocol-hygiene-probes/spec.md`

## Summary

A short run of fixed requests (tool call, tool round trip, thinking off, thinking on) goes between the end of a local
model's load and the moment the chat is told the model is ready. It sits inside `load_model_inner`
([model_loading.rs](../../src-tauri/src/chat/model_loading.rs)), so both the chat's own load and the activation in the
settings pass through it. The load status gets one new phase, `checking`; the existing status line shows it, a "Skip"
button ends it. The requests go straight through `ProviderAdapter::stream_chat` at deterministic sampling with a small token
cap; the verdicts are pure functions over what came back (content, thinking, calls), so they are tested with recorded outputs
and no model. "Leftover markup" is not a new list: it is derived from the markers the output formats already declare
(`ChatFormat::marker`, `stray_markers`, `thinking`), so a new format brings its markers with its parser (FR-007). Results
are one row per model and check in a new device-local table, keyed by the file's SHA-256 and two versions (the checks and
the output support); a row that matches the current file and versions is a result that still holds, anything else runs
again. A failed check is a finding only: a hint in the model picker and a section in the model's settings; nothing in the
chat's tool offer changes (FR-011). The reasoning is in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (rust-version 1.95) in `src-tauri`; TypeScript and Vue 3 (Nuxt) for the status line, the
picker hint and the settings section.

**Primary Dependencies**: Existing only: `tokio`, `tokio-util` (`CancellationToken`), `futures` (stream), `serde_json`,
`haex-crdt` (`Database::read`/`write`), `ts-rs` (bindings in `src/types/bindings`). No new crate.

**Storage**: One new table `model_checks_no_sync` in the vault file (migration `0074`, see research R6 for the number and
the reason it is its own table). Nothing else is stored; the checks hold no conversation text.

**Testing**: `cargo test` with tests in `*_tests.rs` next to their module: the verdicts over recorded raw outputs of the
three formats (clean and each failure kind, pushed through the engine's own output parser, no model); the store (a result
holds, a changed file or version makes it stale, partial runs); the migration; one `#[ignore]` manual test that loads a real
model and measures the run (as `multimodal_spike_tests.rs`). `node --test` for the pure label and hint logic as
`scripts/check-*.ts`. No e2e scenario: the stand-in models of spec 043 load no real model, so there is nothing to probe.

**Target Platform**: Linux, macOS, Windows, Android. The checks run through the same adapter on all of them.

**Project Type**: Desktop and mobile app (Tauri): a backend module, a change to the load flow and three small UI changes.

**Performance Goals**: The four checks finish within 2 minutes on a device without a graphics card with Qwen3-4B (FR-015,
SC-002). Estimate from the self-test (about 16 s per generation there): about four short generations, so 60 to 90 seconds.
This is an estimate; T033 to T035 measure it before the caps of all four checks ship (research R4), and the token caps are set from the measurement.

**Constraints**: The run ends at once when the person skips or the vault closes (FR-001, FR-019); the load has no cancel
token and holds the engine exclusively, so no other model can be picked meanwhile (research R1). A check is written the
moment it finishes, so a run cut off keeps what it had, and nothing is written for a check that did not finish (FR-013). No log line and no stored value holds conversation text or the text a model
wrote; a matched marker is logged, never the answer (SC-006). The commands are guardrails: no agent calls them (ADR 0006,
as `diagnostic_log`).

**Scale/Scope**: Three output formats, four checks plus the speed figure, one row per model and check (about five rows per
installed model).

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

Two layers apply: the haex-vault constitution (`.specify/memory/constitution.md`, hard invariants) and the composed spaex
harness (`.spaex/constitution.md`: Rust guidelines, ponytail, graphify-first authoring, conventional commits, PR for `main`).

- **Secrets, paths, pinned references, review gates** (I to VI): the feature commits none. The example tool and texts are
  fixed product text; the result rows hold a model id, a hash, a status and a kind. **Pass.**
- **VII, relay unavailability**: the checks use only the local engine. **Pass.**
- **ADR 0001** (device-scoped data): its rule says a persistent per-device row needs `vault_device_uuid`, and `_no_sync` is
  for transient state. The rows here are a cache that is rebuilt by running the checks and that proves itself on a copied
  vault file: the key holds the file's hash and the versions, so a copy on another device either matches the file there
  (and is then true) or does not (and is ignored). Spec 112 and the migrations in use (`device_downloaded_models_no_sync`)
  treat `_no_sync` as "stays on the device", so the table follows that. No ADR is needed; spec 112 gets one line in its
  classification (clearable: the checks run again, research R7).
- **Phasing discipline**: the feature adds no capability that a later phase needs first; it extends spec 032 and spec 070,
  both shipped. **Pass.**
- **Ponytail**: no new dependency, no new engine path; the one-step helper and the schema check of the evaluation are
  reused (below); the two deliberate simplifications carry a `ponytail:` comment with their ceiling (research R5, R8).
- **Graphify-first authoring** (graphify snapshot at the fork point, queried 2026-12-05):

  | New artifact                   | Candidate found                                                                                                                                    | Decision                                        |
  | ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- |
  | one step that drains a stream  | `ask` + `Answer` in [chat/eval/runner.rs:154](../../src-tauri/src/chat/eval/runner.rs) (private); a second copy in `chat/compact/summarize.rs:165` | **Extend**, see proposal below                  |
  | schema check of a call's input | `valid_against` in [chat/eval/scoring.rs:135](../../src-tauri/src/chat/eval/scoring.rs)                                                            | Use as is                                       |
  | deterministic decoding         | `Sampling::Deterministic` in `adapters/types.rs`                                                                                                   | Use as is                                       |
  | static template look           | `decide` in [llm/probe.rs](../../src-tauri/src/llm/probe.rs) (tools only)                                                                          | New `decide` for thinking beside it, same shape |
  | a markup list                  | none; the formats declare their markers                                                                                                            | Derive from `FORMATS`, no list                  |

  **Proposal (extend, needs the operator's approval before the first line is written):**
  1. Candidate: `ask` at `chat/eval/runner.rs:154` and its `Answer { calls, text }`.
  2. Shape: widen `Answer` with `reasoning: String`, `completion_tokens: Option<usize>` and `total_ms: u64` (read from
     `StreamChunk::Delta.reasoning` and `StreamChunk::Done`), and make `ask` `pub(crate)` with the error type it already
     has. The evaluation keeps reading `calls` and `text`; nothing there changes.
  3. Lines saved: about 30 (the drain loop with cancellation and error mapping) against a third copy of it.
  4. Proof of use: the tool check calls `ask` once and reads `answer.calls` and `answer.text`; the existing eval tests
     (`runner_tests.rs`) stay green unchanged. `chat/compact/summarize.rs` has the same loop; it is not touched here.

**Pass**, before and after the design, with the proposal above open for the operator.

## Project Structure

### Documentation (this feature)

```text
specs/113-protocol-hygiene-probes/
├── plan.md              # This file
├── research.md          # Phase 0: the decisions and what they rest on
├── data-model.md        # Phase 1: checks, statuses, kinds, the table
├── quickstart.md        # Phase 1: how to see it work and how to measure it
├── contracts/
│   └── model-checks.md  # Phase 1: commands, load phase, events, log line
└── tasks.md             # Phase 2 ($speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src-tauri/src/
├── chat/
│   ├── model_checks/
│   │   ├── mod.rs                 # the gate and the run: order, budget, cancel and skip (its own managed
│   │   │                          #   `ModelCheckState` holds the skip token, so `session.rs`, 511 lines, stays untouched)
│   │   ├── requests.rs            # the fixed texts, the example tool and the token caps of each check
│   │   ├── verdict.rs             # pure: stream outcome -> status and failure kind
│   │   ├── store.rs               # rows: results that hold, missing checks, replace, list
│   │   ├── commands.rs            # skip, list results, run again
│   │   ├── fixtures/              # recorded raw outputs per format, clean and each failure
│   │   └── *_tests.rs
│   ├── model_loading.rs           # one call before set_model_ready, phase `checking` (925 lines already, see T019)
│   ├── events.rs                  # event `model-checks-updated`
│   └── eval/runner.rs             # `ask` widened and made pub(crate) (proposal above)
├── llm/
│   ├── probe.rs                   # `decide` for the thinking toggle, beside the tool one
│   └── llamacpp/
│       ├── adapter.rs             # probe_thinking_template for the loaded model
│       └── formats/mod.rs         # leftover_markup() from FORMATS; OUTPUT_SUPPORT_VERSION
├── lib.rs                         # manage ModelCheckState, register the three commands
├── adapters/mod.rs                # ProviderAdapter::probe_thinking_template and output_format (defaults: Inconclusive, None)
└── identity/
    ├── migrations.rs              # registers 0074
    └── migrations_model_checks.rs # CREATE TABLE model_checks_no_sync (+ _tests)

src/
├── composables/useChat.ts         # ModelLoadPhase += 'checking'; skip, list, run again
├── stores/models.ts               # label for 'checking'; findings for the picker
├── components/chat/StatusBanners.vue   # "Skip" while the phase is checking
├── components/chat/ModelSelection.vue  # passive hint at a model with a failed check
├── components/settings/InstalledModels.vue  # results, speed, "Run again"
├── i18n/locales/en.json, de.json
└── types/bindings/                # generated by ts-rs
```

**Structure Decision**: One new backend module under `chat/` (it runs inside the chat's load and shares its cancellation),
one table with its migration, two small additions to existing traits and modules, and UI changes in the places that already
show a model's load status, its picker entry and its settings.

## Complexity Tracking

| Departure                                                                                                                             | Why it is needed                                                                                                            | Simpler thing rejected                                                                                            |
| ------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Results kept per check, not per run (diverges from the wording "no result for an unfinished run" of the first spec draft, now FR-013) | Without it a slow device that never finishes in the budget would wait the whole budget at every load, forever (research R3) | One row per run: simpler, but loops on a slow CPU                                                                 |
| A new table instead of a column on `device_downloaded_models_no_sync`                                                                 | Spec 112 must classify each table: the file registry is protected, the results are clearable (research R6)                  | A JSON column on the registry table: one migration line less, but protected and clearable data would share a kind |
