# Research: Protocol-hygiene probes for local models

Facts below were read from the code on 2026-12-05 (branch `main` at the fork point) unless a line says it is an estimate.

## R1 – Where the run sits in the load flow

**Decision**: Run the checks inside `load_model_inner` ([chat/model_loading.rs](../../src-tauri/src/chat/model_loading.rs)),
after the engine is in memory and before the session is published and `set_model_ready` / the `Ready` event go out. The load
gets a new phase `LoadPhase::Checking` (wire value `checking`, like `loading`). The run takes one token, the one "Skip"
cancels; the end of the vault ends it through the vault's gate (`state.gate().run`), as it ends every load.

**Rationale**: The spec asks for the model to be offered in the chat only after the checks (clarification 2026-12-05). The
chat already treats "not ready" as "cannot write": `model-load-status` carries `loading` plus a phase, the store turns the
phase into a label (`loadingLabel` in `stores/models.ts`), and `StatusBanners.vue` shows it. A new phase therefore needs one
enum variant, one label and one button, and no second mechanism for "the model is not usable yet". The chat's
load runs with no cancel token (`load_model_command` passes `None`) and holds the engine lock exclusively
(`acquire_for_load`, `chat/model_lock.rs`): while the checks run, a second pick or an unload is refused with the existing
in-progress error. That is today's rule for any engine load. The operator accepted it for the checks (analysis A2, option
1, 2026-12-05): the way out of the wait is "Skip", not a second pick. The gate needs no cancel path of its own beyond Skip
and the vault's gate.

Both modes pass here. `LoadMode::Chat` (the person picks the model) and `LoadMode::Activate` (the settings load it) call
`load_model_inner`; a model that is already in memory is `held` and does not load again. A held model still runs any checks
whose results are missing after a prior skip or interruption, as required by FR-013. The gate therefore applies to a newly
loaded local model or a held local model with missing checks; api-key and delegate models never reach it (FR-016).

**Alternatives considered**: (a) Run after `Ready`, like the self-test, and block the composer in the frontend: two places
would have to agree on "not usable", and a message typed in the gap would race the run. (b) Run at the end of a download:
rejected, the checks need the loaded model and a download must not load one (spec Edge Cases, FR-001).

## R2 – The requests go through `stream_chat`, not through the evaluation runner

**Decision**: Each check is one request through `ProviderAdapter::stream_chat` with `Sampling::Deterministic`, no system
prompt, a fixed user text and a small `max_new_tokens`. The stream is drained by a one-step helper that returns the thinking
text and the `Done` figures. Its cancellation select covers opening the request as well as draining the stream, so Skip,
vault closure and both deadlines can end an in-flight open immediately. The verdicts are pure functions over that answer.

**Rationale**: The evaluation runner scores "which action did the model choose" against the real tool registry and the
example sentences; it needs action definitions, the search tool and the tool snapshot, and its self-test takes about 1.3
minutes for five sentences. The checks need none of that: a fixed tool, a fixed question, and a read of what came out of the
engine's own output parser. The evaluation runner's `ask` does the draining and error mapping, but its cancellation select
begins only after `stream_chat` has returned. Reuse its drain logic while extending cancellation over the entire request
future; a second copy exists in `chat/compact/summarize.rs`, and a third would be the "similar but different" copy the
graphify-first rule warns about.
`valid_against` (`chat/eval/scoring.rs:135`) already checks a call's input against a schema; the tool check uses it as is.

**What is read**: the verdict sees `Delta.content`, `Delta.reasoning`, `ToolCalls`, and `Done` after the engine parser runs,
plus the parser's evidence of any recognized tool or thinking fragments it removed. The evidence survives removal so a
wrapper-free Qwen call cannot become indistinguishable from an answer after parsing. For tests, a recorded raw output is pushed through the engine's own output parser (the streamer in
`llm/llamacpp/streaming.rs` and `ChatFormat::parse`) to give the same chunks; the verdict is then pure. This is how FR-008 is
met: the verdict needs no model; the parsing step is the engine's own code under test.

**Alternatives considered**: Feeding the engine's parser a recorded text only (skipping `stream_chat`) tests the parser but
not the path the chat uses; the real-model manual test (R4) covers that path once.

## R3 – Results are kept per check, so a slow device converges

**Decision**: Each finished check is written as its own row, in its own transaction, the moment it finishes (a run dropped by a closing
vault therefore keeps what finished); a check that did not finish is not written. At the next load
only the checks without a row that still holds run again. A run that ends early (skip, vault close, budget) keeps what finished.

**Rationale**: The spec's first reading was "an unfinished run is no result, run again at the next load". On a device where
the whole run does not fit the budget, that makes every load of that model wait the full budget and finish nothing, for as
long as the person uses the model. With one row per check the run converges: each load finishes at least the checks it can,
and the missing ones get shorter each time. The user-visible rules stay the same: a cut-off check is shown as "not finished",
never as a verdict (US4 scenario 2), and nothing half-finished is stored. FR-013 and the Edge Cases of the spec were
reworded to say this (2026-12-05).

**Alternatives considered**: One row per run (simpler, loops on a slow CPU); a retry counter that gives up after three runs
(adds state and a silent "never checked" model, which the operator chose against by requiring the checks before first use).

## R4 – Budget and token caps: measure first

**Decision**: One deadline of 120 s for the whole run (FR-003, FR-015); a check does not start with less than 4 s left; the
budget ending leaves the unstarted checks "not finished". Each request also has a 90 s deadline: reaching it before the
shared deadline writes a completed `error` row; if the shared deadline arrives first, the check is not finished. Provisional
caps per request: tool call 192 tokens, round trip 128,
thinking off 32, thinking on 384. Before the caps of the four checks ship (T033 to T035), an `#[ignore]` manual test loads Qwen3-4B on a CPU-only build,
runs the four checks and prints the time and tokens of each; the caps and SC-002 are set from that run. The first pull request
ships the tool check alone, one short request, with the provisional cap; T025 notes its time on a CPU.

**Rationale**: The only measured figure is the self-test (about 1.3 minutes for five sentences, spec 032 `eval-results.md`,
about 16 s per generation). Four short generations should fit in 60 to 90 s; that is an estimate and is the one number in
this plan that has to be measured before it is trusted. The thinking-on request is the long one (a thinking model writes
before it answers), hence the largest cap; an answer cut by the cap has no leak in it and the check passes (R8).

## R5 – Two versions decide whether a result still holds

**Decision**: `CHECK_SUITE_VERSION` (a constant in `chat/model_checks/mod.rs`: the fixed texts, the example tool, the caps
and the verdict rules) and `OUTPUT_SUPPORT_VERSION` (a constant in `llm/llamacpp/formats/mod.rs`: the output formats and
their parsers). A row holds when its file hash and both versions equal the current ones. A unit test pins a digest of the
declared markers of `FORMATS`, so adding or changing a marker without bumping `OUTPUT_SUPPORT_VERSION` fails the test.

`// ponytail:` the test sees a change to the declared markers, not a change inside a parser. The ceiling is that a parser fix
that touches no marker needs a manual bump; the review of a change to `formats/` is where that is caught. Upgrade path: a
digest of the parser's own recorded-output fixtures instead of the markers.

**Rationale**: The app version would invalidate every result at every update and make each model wait again after each
update; a hash of the markers alone misses parser logic. A hand-bumped constant with a test on the declared markers is the
smallest thing that catches the common change and costs no wait on an unrelated update.

## R6 – One table of its own, migration `0074`

**Decision**: A new CRDT-tracked table `model_checks` (migration `0074_model_checks`, file
`identity/migrations_model_checks.rs`), primary key `(vault_device_uuid, model_id, check_name)` with a foreign key to
`known_devices(vault_device_uuid)` and `ON DELETE CASCADE`.

**Rationale**: The latest migration in `identity/` is `0073_link_resume`; `0074` is the next. Another open change may take
the number first, so the number is confirmed when the migration is written (a task). Its own table, not a column on
the model registry: spec 112 classifies each table as clearable or protected and the file registry is protected (deleting
it forgets installed models), while the checks are clearable (they run again). Two kinds in one table could not be
classified. The row holds the file hash, so a result for a replaced file is recognisably stale.

The registry hash is trusted metadata, not necessarily the bytes used by an override load. Hash the file actually loaded and
key check rows to that SHA-256; do not modify `models.file_sha256`. This also gives an override load with a `NULL` registry
hash a stable identity. Verify the loaded file hash is the one passed to the gate.

## R7 – Device-scoped, copy-safe, and a line for spec 112

**Decision**: Results are scoped to `vault_device_uuid` in the synced `model_checks` table. Spec 112's classification gets
one line: kind `model-checks`, clearable, source `model_checks` rows for the current device.

**Rationale**: The output format and measured speed belong to the device that ran the check. ADR 0001 requires persistent
per-device rows to include `vault_device_uuid`, and reserves `_no_sync` for transient state. The UUID is part of the key and
queries filter by the current UUID. Although a copied or synced row may physically exist on another device, that device's
new UUID prevents it from reusing the source device's result or speed. The spec 112 test that fails on an unclassified
table will catch a missing classification line.

## R8 – Verdicts, the markup list and the speed figure

**Decision**:

- **Leftover markup** comes from `FORMATS` (Gemma4, QwenXml, Hermes): each format's `marker()` and `stray_markers()` are
  _tool_ markup, each format's `thinking().open/close` is _thinking_ markup. Qwen XML declares `<function=`, `<parameter=`,
  `</function>`, `</parameter>` and `</tool_call>` as stray markers; Hermes declares `</tool_call>`. Its parser must remove
  these stray fragments from returned content as promised by the `ChatFormat` contract. The parser must preserve evidence
  of removed fragments for the verdict, so wrapper-free Qwen calls are still classified as leaked tool markup, including
  in round-trip answers. One function, `leftover_markup(text)`, returns which kind and which marker matched, looking for
  marks of every format, not only the detected one (a model may write another
  family's syntax). Thinking markers win if the same substring is also declared as a tool stray marker; test Gemma's
  `<channel|>` as thinking markup. Match the complete `<|channel>thought` opener before any shorter prefix so it is not
  classified as a tool leak. A new format that implements `ChatFormat` is covered without a second list (FR-007).
- **Every request's content** is read for both kinds of recognized markers. The thinking checks therefore only add the
  on/off toggle; a model that emits a thinking marker in a tool check is caught there too. Plain prose cannot be reliably
  distinguished from an answer and is out of scope.
- **Tool check**: error, then markup in the content (`leaked_tool_call` or `leaked_thinking`), then no call (`no_call`),
  then a wrong tool name or an input that fails `valid_against` (`call_not_valid`), then passed.
- **Round trip**: the history is user message, `ChatRole::ToolCall`, `ChatRole::ToolResult`; it fails with
  `no_answer_after_result` when the content is empty or another call arrives, and with a leak kind on markup.
- **Thinking off / on**: a request with `reasoning_requested` false / true and no tools; recognized thinking markup in the
  content fails it.
  Whether thinking can be toggled is read from the template the way `llm/probe.rs` reads tool support: render with
  `enable_thinking` false and true and compare (`ThinkingTemplateProbe::{Toggles, Fixed, Inconclusive}`). Only `Toggles`
  runs the two thinking checks; otherwise both are `skipped` (spec US2 scenario 3).
- **Tool checks are skipped** when the existing template probe says `IgnoresTools` (spec Edge Cases).
- **Speed** is not a request of its own: `1000 * sum(completion_tokens) / sum(duration_ms)` over the latest holding row
  for each check with token counts, read from `StreamChunk::Done`. This is an aggregate across retained checks and can span
  different loads; it is absent when there are no eligible rows or their total duration is zero.

`// ponytail:` the speed figure includes prompt processing and the first cold run, so it undershoots the steady rate. The
ceiling is "one rough number on this device" (the spec says so on the page). Upgrade path: take the rate of the last check
only. The thinking-on check passes when the cap ends the request before an answer, because the check looks for leaks and an
unfinished answer has none; a leak after a very long thought goes unseen.

## R9 – What the person sees, and "Run again"

**Decision**: While the phase is `checking`: the existing status line reads "Checking {modelName} for first use…" and carries a
"Skip" button (`skip_model_checks`). A failed check puts a passive hint at the model in the picker
(`ModelSelection.vue`) that leads to `InstalledModels.vue`, where a section lists each check with its status, kind and
sentence, the speed, and a "Run again" button. "Run again" uses the normal model activation path to load the model if
needed (or reload it if already active), then runs every check and replaces each earlier row only when that check finishes.
If the run is skipped, unfinished checks keep their previous rows.

**Rationale**: Running in place while the chat uses the same engine would need a second guard against a running turn; using
normal activation reuses the whole load flow, including the "checking" status and the skip. `// ponytail:` the ceiling is
the load time of the model on a re-run.

## R10 – What is logged

**Decision**: One line per finished check through the diagnostic log (spec 098), as `selftest.rs` logs through `log`:
model id, format name, check, status, kind, duration, the matched marker (a fixed string from the formats, never the answer),
and the two versions. The format name needs one more default method on the adapter trait (`output_format`), because the
chat state does not expose it today.

**Rationale**: SC-005 asks that a maintainer can name the format and the kind from the log alone, and SC-006 that no
conversation text and no model text is in it. The matched marker is enough to open a parser issue; the answer text is not
needed and is not kept.

## R11 – Unknown family versus deviating output (a correction of the first spec draft)

The engine chooses the format from the model file's chat template (`formats::detect`) (spec 070 US3). A template it does not
recognize can still load for requests without tools; those models reach the checks, while tool checks are skipped when the
template probe says it ignores tools. The checks also cover files whose template matches a known format but whose output
deviates: a fine-tune, a newer version of a known family, or an odd quantisation. The spec's Background and first story
describe both cases.
