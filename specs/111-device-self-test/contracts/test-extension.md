# Contract: an extension that delivers suites

Any extension that follows this contract may deliver suites; the project's own is `apps/haex-selftest` in the
repository haextension. The app labels
each result with the extension's id and name. That is information, not trust (spec FR-011).

## What the extension declares

- In its manifest, a tool `selftest_run` with the input `{ runId: string, suite: string, deadlineMs: number, files?: {
[name: string]: string } }` and the result `{ done: boolean, count: number }`. `files` names the absolute paths of the
  test files the app wrote for the run (research A5): for the file stream suite `data` (1 MiB, byte `i` is `i % 251`) and
  `film` (a short MP4). The tool's declared effect is the one of a read of the device (no vault writes
  beyond its own table). The install confirms it like any tool (ADR 0004, direction A). The name has no dot: the
  manifest format allows `[a-z][a-z0-9_]{0,31}` for a tool. The app runs only a tool that declares the effect `read`.
- A migration that creates the table `selftest_results_no_sync` in its own prefix (extensions may own `_no_sync` tables,
  ADR 0008 and `extensions/sql/migrate_rules.rs`). No other table may reference it: the app leaves the rows of a referenced
  table where they are.
- A list of its suites in the manifest block `selftest.suites`: `{ "selftest": { "suites": [{ "id": "files", "name": "File streams" }] } }`,
  so the page can list them before a run. An id is lower case letters, digits and `-` (at most 64 characters), a name at
  most 256 characters, ids are unique; a list that breaks a rule counts as none.

## The table

| Column                    | Type             | Rule                                                           |
| ------------------------- | ---------------- | -------------------------------------------------------------- |
| `run_id`                  | TEXT             | The id the app passed to the tool                              |
| `seq`                     | INTEGER          | Order, unique with `run_id`                                    |
| `suite`                   | TEXT             | A suite the extension listed                                   |
| `check_id`                | TEXT             | Stable id, at most 128 characters                              |
| `name`                    | TEXT             | At most 256 characters                                         |
| `outcome`                 | TEXT             | `passed`, `failed`, `skipped`, `not_applicable`, `measurement` |
| `duration_ms`             | INTEGER          | 0 to 3 600 000                                                 |
| `detail`                  | TEXT             | At most 8 KiB, shown as text only                              |
| `value`, `unit`, `target` | REAL, TEXT, REAL | Only for `measurement`; finite numbers                         |

The app calls the tool once per suite and empties the table of the run after each call (step 4), so `seq` must stay
unique across those calls without reading it back from the table: a row that repeats a `seq` of the run is dropped.

## What the app does

1. Calls the tool for each chosen suite with a deadline; the host opens the extension's window when none is open and
   draws it behind the active window, never minimized: a video does not play in a frame that was never drawn. The focus
   stays where it is, so the page keeps showing the run.
2. Reads the rows of `run_id` with the raw connection after the call ends or the deadline passes.
3. Validates each row against the table above; keeps valid rows, counts the rest in `droppedRows` with the reason; stops at
   500 rows or 256 KiB per run and extension.
4. After harvesting, deletes every extension-table row for that `runId`, including invalid or over-limit rows. The core
   `selftest_results_no_sync` table is the retained copy and is cleared through the `self-test` kind of spec 112. Startup
   cleanup also removes buffer rows for an interrupted run.
5. A measurement is judged only on a reference device (R15).
6. A frame that does not start is a failed check with the reason the host saw (policy, web view), and the app's own suites
   still run (US3 scenario 2). A tool call that outlives its deadline is a failed check that says where it stopped.

## The project's extension

First suite: the file streams of spec 109 (open a stream, read ranges, play and seek a video, a refused address, close),
with the checks of `scripts/e2e/scenarios/extension-file-streams.test.ts` so the real frame is checked on Windows and
macOS too. One part stays with the e2e scenario: a frame cannot see whether another local listener was asked, so the suite
tries only addresses of the media server outside the extension's own path. It is signed with a private key only the maintainers hold (research A4) and embedded in the app as a resource.
