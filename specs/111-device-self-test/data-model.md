# Data model: Device self-test

All tables end in `_no_sync` (ADR 0001 exception, as ADR 0026 for the chat ratchet): they hold device details and must not
reach other devices. They travel with a copy of the vault file, which the spec accepts. One migration creates them (next
free number). The runs, the results and the report folder are the kind `self-test` of the registry of spec 112, clearable. The state
table is its own kind `self-test-state`, protected: deleting the rows of a kind deletes every row of its tables, and the
declaration, the reference mark and the active run must survive "delete all results" (SC-014, FR-009).

## `selftest_state_no_sync` (one row)

| Column             | Type    | Meaning                                                                    |
| ------------------ | ------- | -------------------------------------------------------------------------- |
| `id`               | INTEGER | Always 1 (a check constraint makes a second row impossible)                |
| `declared`         | INTEGER | 1 when the person declared this vault a test vault                         |
| `declared_at_ms`   | INTEGER | When, NULL when not declared                                               |
| `reference_device` | INTEGER | 1 when this device is marked as a reference device                         |
| `level_before`     | TEXT    | The diagnostic log level before the active run, NULL when no run is active |
| `active_run`       | TEXT    | The run id in progress, NULL when none                                     |

## `selftest_runs_no_sync`

| Column             | Type    | Meaning                                                                                    |
| ------------------ | ------- | ------------------------------------------------------------------------------------------ |
| `run_id`           | TEXT PK | A UUID                                                                                     |
| `started_at_ms`    | INTEGER | Start                                                                                      |
| `ended_at_ms`      | INTEGER | End, NULL while running                                                                    |
| `state`            | TEXT    | `running`, `done`, `stopped` (developer mode off), `interrupted` (found at the next start) |
| `vault_kind`       | TEXT    | `published` or `custom`                                                                    |
| `summary_json`     | TEXT    | Counts per outcome                                                                         |
| `environment_json` | TEXT    | The environment of the report (R11), typed fields only                                     |
| `report_file`      | TEXT    | File name of the saved report in `<vault>/selftest/`, NULL until saved                     |

## `selftest_results_no_sync`

| Column                    | Type             | Meaning                                                                     |
| ------------------------- | ---------------- | --------------------------------------------------------------------------- |
| `run_id`                  | TEXT             | FK to the run, `ON DELETE CASCADE`                                          |
| `seq`                     | INTEGER          | Order of arrival                                                            |
| `suite`                   | TEXT             | `platform`, `files`, `media`, `vectors`, `memory`, or the extension's suite |
| `check_id`                | TEXT             | Stable id, the row of the merged table                                      |
| `name`                    | TEXT             | Readable name                                                               |
| `outcome`                 | TEXT             | `passed`, `failed`, `skipped`, `not_applicable`, `measurement`              |
| `duration_ms`             | INTEGER          | Duration                                                                    |
| `detail`                  | TEXT             | What was seen, a reason for skipped and not applicable                      |
| `tried`                   | TEXT             | For a failure: what was tried                                               |
| `value`, `unit`, `target` | REAL, TEXT, REAL | A measurement and the target of its specification                           |
| `judged`                  | INTEGER          | 1 when the measurement counted as passed or failed (reference device)       |
| `source`                  | TEXT             | `app`, or the id of the extension that delivered it                         |

Primary key `(run_id, seq)`.

## In memory and on disk

- **Check**: id, suite, dependencies, deadline, `run`; outcome as in R5.
- **Run guard**: one value in `SelfTest` state; a second start finds it taken.
- **Saved reports**: `<vault>/selftest/<run_id>.json` and `.txt` (the file for programs and the text for people), and the
  scrubbed copy for a public ticket `<run_id>.public.json`; folder `LocalFolder::SelfTestReports` of spec 112.
- **Scratch of a run**: `<cache>/selftest/<run_id>/`, removed at the end and at the next start.

## State of a run

```text
running ──► done
   │──────► stopped       (developer mode switched off between checks)
   └──────► interrupted   (the app ended; set at the next start)
```

## Rules

- A run in a vault that is neither published nor declared does not exist: the start is refused before a row is written.
- `vault_kind` is fixed at the start.
- A result row of an extension is validated before it is stored (R8) and carries the extension id in `source`.
- Deleting a run deletes its results (cascade) and its report files; the diagnostic log is not touched.
