# Data model: Protocol-hygiene probes for local models

## Check

Four checks, each a fixed request against the loaded model. The name is a stored string.

| Name              | What it asks                                                                  | Runs when                                           |
| ----------------- | ----------------------------------------------------------------------------- | --------------------------------------------------- |
| `tool_call`       | "Use the get_weather tool to check the weather in Paris." with one fixed tool | the template does not ignore tools (else `skipped`) |
| `tool_round_trip` | the call above with a fixed result; asks for the final answer                 | as `tool_call`                                      |
| `thinking_off`    | a fixed arithmetic question, thinking not requested                           | the template toggles thinking (else `skipped`)      |
| `thinking_on`     | the same question, thinking requested                                         | as `thinking_off`                                   |

The speed figure is not a check: it is derived from the finished rows (below).

## Status

`passed`, `failed`, `skipped`, `error` are stored. `not_finished` is a state of a check that has no row: it is shown, never
written (spec FR-009, FR-013). The stored `verdict` cell contains the status and, for failures, the kind as `failed:<kind>` so sync applies both atomically.

## Failure kind

Stored in the same `verdict` cell as `failed:<kind>`; other statuses have no failure kind.

| Kind                     | Meaning                                                                  | Set by                         |
| ------------------------ | ------------------------------------------------------------------------ | ------------------------------ |
| `leaked_tool_call`       | tool-call markup is in the answer text                                   | any check (markup of a tool)   |
| `leaked_thinking`        | thinking markup is in the answer text                                    | any check (markup of thinking) |
| `no_call`                | the model answered in words and made no call                             | `tool_call`                    |
| `call_not_valid`         | a call was made, but of another tool or with an input the schema rejects | `tool_call`                    |
| `no_answer_after_result` | the answer after the tool result is empty or is another call             | `tool_round_trip`              |

An engine error is the status `error`, never a failure kind (spec FR-004, Edge Cases).

## Table `model_checks` (migration `0074`)

| Column              | Type             | Notes                                                                   |
| ------------------- | ---------------- | ----------------------------------------------------------------------- |
| `vault_device_uuid` | TEXT NOT NULL    | the device whose model produced these results; FK to `known_devices`    |
| `model_id`          | TEXT NOT NULL    | catalog id or `models.id` of the local model                            |
| `check_name`        | TEXT NOT NULL    | one of the four names above                                             |
| `verdict`           | TEXT NOT NULL    | `passed`, `skipped`, `error`, or `failed:<failure_kind>`; one CRDT cell |
| `matched_marker`    | TEXT NULL        | the fixed marker string a leak matched; never the answer text           |
| `duration_ms`       | INTEGER NOT NULL | time of the request; 0 for `skipped`                                    |
| `completion_tokens` | INTEGER NULL     | from the stream's `Done`; for the speed figure                          |
| `file_sha256`       | TEXT NOT NULL    | SHA-256 of the file actually loaded for the check                       |
| `suite_version`     | INTEGER NOT NULL | `CHECK_SUITE_VERSION` at the time                                       |
| `support_version`   | INTEGER NOT NULL | `OUTPUT_SUPPORT_VERSION` at the time                                    |
| `finished_at`       | INTEGER NOT NULL | epoch milliseconds                                                      |

Primary key `(vault_device_uuid, model_id, check_name)`, with `ON DELETE CASCADE` to `known_devices`. Results are queried
only for the current device UUID. A synced row from another device, or one carried by a copied vault file, never counts as
this device's result. No conversation text, no model text, no path.

## Rules

- A row **holds** when `file_sha256` equals the SHA-256 of the file actually loaded for the model and both versions equal
  the current constants. Hash the loaded file even when an override load bypasses registry integrity checks or
  `models.file_sha256` is `NULL`; never change the trusted registry hash as part of this check. A row that does not hold is
  replaced when its check runs again; it is shown as stale until then.
- The checks **missing** for a model are those of the four names without a row that holds. No missing check: the model is
  offered without a wait (FR-018). The gate runs only the missing ones.
- Each check writes its own row, in its own transaction, **the moment it finishes**; nothing is written for a check that did
  not finish. A run cut off at any point (skip, closed vault, budget) therefore keeps what finished before it.
- **Speed** for a model = `1000 * sum(completion_tokens) / sum(duration_ms)` over the latest holding row for each check
  with token counts. It is an aggregate across retained checks and can span different loads; absent when there are none or
  their summed duration is zero.
- **Has a finding** (for the picker hint, FR-017) = at least one holding row with status `failed`.
- A changed model file has a different loaded-file hash, so every row for its earlier bytes stops holding without a delete.
  "Run again" keeps earlier rows until each replacement result is written.

## State of the load, per model

```text
loading ──▶ checking ──▶ ready            (some check missing, finished or skipped)
loading ──────────────▶ ready             (every check holds: no wait)
checking ──▶ ready                         (Skip, or the budget ends: finished checks kept)
checking ──▶ (run dropped)                 (vault closed: finished checks kept)
```
