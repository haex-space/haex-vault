# Contract: model checks

All commands are guardrails: no agent calls them (ADR 0006, as `diagnostic_log`). Types are generated for the frontend by
`ts-rs` into `src/types/bindings`. Wire names are camelCase in payloads and snake_case in command names, as elsewhere.

## Load status

The existing `model-load-status` / `model-load-progress` events and `model_load_status` command gain one phase.

| Phase      | When                                                               | Frontend label (`chat.loading.checking`)              |
| ---------- | ------------------------------------------------------------------ | ----------------------------------------------------- |
| `checking` | after the engine is in memory, while at least one check is missing | "Checking {modelName} for first use…" + a Skip button |

`ModelLoadPhase` in `useChat.ts` becomes `'connecting' | 'loading' | 'cuda-jit-warmup' | 'checking' | 'ready'`. The phase
never appears for a model whose checks all hold, nor for an api-key or delegate model.

## Commands

### `skip_model_checks() -> ()`

Ends the running checks of the loading model: the finished checks keep their rows, the load goes on to `ready`. No effect
when no checks run. Idempotent.

### `list_model_check_results(modelId?: string) -> ModelCheckReport[]`

```text
ModelCheckReport {
  modelId: string
  checks: [{ name, status, failureKind?, matchedMarker?, durationMs, stale: boolean }]
  missing: string[]            // names of checks without a row that holds
  tokensPerSecond?: number     // the derived figure; absent without data
  hasFinding: boolean          // at least one holding row failed
}
```

Without `modelId` it returns one report per installed local model that has any row for the current `vault_device_uuid` (the
picker reads `hasFinding` from it). With `modelId`, it returns one report even when no rows exist; all four checks are
listed in `missing` and `checks` is empty. A result written by another device is never returned or treated as complete.
Never returns text of a conversation or of a model answer.

### `rerun_model_checks(modelId: string) -> ()`

Loads the model through the normal settings activation path if it is inactive (or reloads it if already active), then runs
every check even if its current result still holds. Each earlier row is replaced only when that check finishes; if the run
is skipped, unfinished checks keep their previous rows. Refused (`InvalidInput`) while a turn of the chat is running, as a
model pick is.

## Events

| Event                  | Payload              | When                                                                                |
| ---------------------- | -------------------- | ----------------------------------------------------------------------------------- |
| `model-checks-updated` | `{ "modelId": "…" }` | a result row was written or replaced for the model; the picker and settings re-read |

## Backend interfaces (not wire)

- `ProviderAdapter::probe_thinking_template(&self) -> ThinkingTemplateProbe` (`Toggles` / `Fixed` / `Inconclusive`;
  default `Inconclusive`; the llama.cpp adapter renders its template with `enable_thinking` false and true).
- `ProviderAdapter::output_format(&self) -> Option<&'static str>` (default `None`; the llama.cpp adapter returns
  `ChatFormat::name()`), for the log line.
- `formats::leftover_markup(&str) -> Option<Leftover { kind: Tool | Thinking, marker: &'static str }>` over every entry of
  `FORMATS`.
- Verdict functions in `model_checks/verdict.rs`: a pure function per check from the drained answer (content, thinking, calls,
  finish reason) to `(Status, Option<FailureKind>, Option<&'static str>)`.

## Log line (diagnostic log, spec 098)

One line per finished check, level info:

```text
model-check model=<id> format=<name|-> check=<name> status=<status> kind=<kind|-> marker=<marker|-> ms=<n> suite=<v> support=<v>
```

`marker` is a fixed string from the formats; the answer text is never logged (SC-006). A run that ends early logs one line
`model-check model=<id> ended=<skipped|closed|budget> finished=<n> missing=<m>`.
