# Data model: Remote agent host core

What the host keeps on its machine, and what the controller holds in memory. The wire form of the messages is in
[contracts/protocol.md](contracts/protocol.md).

## Transcript store

One SQLite file per device, `<AppLocalData>/agent-host/host.db` (research R5). WAL. Not vault data, never synced. Schema
version in `meta`. Times are milliseconds since the Unix epoch.

| Table              | Columns                                                                                                                                                                                                           | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `meta`             | `key` PK, `value`                                                                                                                                                                                                 | `schema_version`; monotonic `time_high_water_ms` used for command validity and nonce pruning; immutable `skew_tolerance_ms` for this store lifetime; `time_high_water_ms` is raised and persisted at every incoming command and by a 60-second tick                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `sessions`         | `id` PK (UUID), `title`, `agent`, `project`, `branch` null, `origin`, `level`, `state`, `state_reason` null, `parent_id` null, `created_at`, `ended_at` null                                                      | `origin`: `host`, `vscode`, `cli`; `level` 1 to 3; the description of FR-011                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `events`           | `session_id`, `seq`, `type`, `body` (JSON), `created_at`, PK (`session_id`, `seq`)                                                                                                                                | One row per transcript event, in order; never updated or deleted by the host                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `event_streams`    | `session_id`, `next_seq`                                                                                                                                                                                          | The next number to give to an event of the session; one numbering for every controller, because each controller is sent the same events                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `result_streams`   | `recipient`, `next_seq`                                                                                                                                                                                           | The next number for a `result` to that controller (the control stream is per controller, because a result goes to the one who asked)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `results`          | `recipient`, `seq`, `command_type`, `body` (JSON), `created_at`, PK (`recipient`, `seq`)                                                                                                                          | Durable result body for control-gap recovery; retained after relay acceptance; removed after 30 days; for `list`, `resultHistory`, `history` and `output` the body holds only the outcome and the cursor                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `command_streams`  | `session_id` (`''` for the control stream), `sender`, `last_seq`                                                                                                                                                  | The highest command number seen from that controller in that stream (informational; gaps are normal)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `outputs`          | `session_id`, `output_id`, `kind`, `data` BLOB, `cut` (0/1), `file_key` BLOB null, `file_sha256` null, `plain_sha256` null, `file_place` null, `file_url` null, `file_since` null, PK (`session_id`, `output_id`) | A step result, full oversized request JSON or the whole text of an `input` event (kind `input`) stored whole, at most `OUTPUT_MAX_BYTES`; `cut` is 1 when a longer one was cut there, and its fetch then says `truncated`. For an output over `OUTPUT_INLINE_BYTES` the file columns are set before the first upload attempt (contracts/protocol.md, "Outputs"): `file_key` 40 bytes (AES key, then nonce prefix), the hashes lower-case hex, `file_place` from `BlobStore::place`, `file_since` the high-water time of that attempt; `file_url` when the upload ended. Deleting the file clears all six; outputs are not deleted in this spec; a later pruning must delete an output's file first |
| `requests`         | `session_id`, `request_id`, `kind`, `state`, `answered_by` null, `opened_at`, `closed_at` null, `closed_reason` null, PK (`session_id`, `request_id`)                                                             | `kind`: `question`, `approval`; `state`: `open`, `answered`, `closed`; `answered_by` is the controller key, or empty for the machine, which the `answered` event names `machine` (amendment 2026-12-22)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `nonces`           | `sender`, `nonce`, `expires_at`, `replayed` (0/1), PK (`sender`, `nonce`)                                                                                                                                         | A nonce of a command from that sender, accepted or refused, also by the validity check (contracts/protocol.md, "Nonces"); `replayed` is 1 once a copy was refused `replay`, and a later copy is dropped without a result or log row; removed only after `expires_at` plus tolerance is below durable `time_high_water_ms`                                                                                                                                                                                                                                                                                                                                                                          |
| `outbox`           | `session_id`, `seq`, `recipient`, `sealed` BLOB, `expires_at`, `attempts`, `next_try_at`, PK (`session_id`, `seq`, `recipient`)                                                                                   | The sealed message still to publish to one controller (research R10); `session_id` is empty for control results, removed after the relay took it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `command_log`      | `id` PK, `at`, `sender`, `session_id` null, `type`, `nonce` null, `outcome`, `reason` null                                                                                                                        | FR-010; `nonce` lets the result of an `output` still waiting for its upload be appended later, also by the recovery; rows of `output` are removed after 30 days whatever their outcome; outcomes include `accepted-pending`, `accepted`, `refused`, `delivery-uncertain`, and `cancelled` (an accepted command still waiting for the agent when `interrupt` or `stop` was delivered or the session ended, or a `start` whose agent a `stop` kept from launching); rows of accepted read-only commands (`list`, `resultHistory`, `history`, `output`) and `ignored` rows are removed after 30 days, all other rows are kept until the person deletes them                                           |
| `unlisted_senders` | `sender` BLOB PK (empty for the shared row), `first_at`, `last_at`, `last_type`, `count`, `answered`                                                                                                              | FR-009, FR-010: one row per sender not on the list, for at most `UNLISTED_SENDERS_MAX` (32) senders; the messages of any further sender are counted in the shared row. A sender gets its one `notAllowed` result with its first command, which sets `answered`; kept until the person deletes them                                                                                                                                                                                                                                                                                                                                                                                                 |

**Atomic together** (one transaction): giving the next event or result sequence number and appending the event or result
(and its outbox row); persisting each result body in `results` before publication; recording a sender-scoped nonce and
applying the effect of its command; advancing `time_high_water_ms` and pruning expired nonces; answering a request and
appending the `answered` event; accepting an `instruction` or `interrupt` and appending its `input` event; taking an
`answered` line of the agent, cancelling the overtaken queued `answer` and appending `answered` by the machine; setting a copy's `parent_id` and appending `linked`; storing an output's `file_url`, appending a result for each fetch that
waited for its upload and settling their log rows; in the recovery, appending the `hostRestarted` result of each waiting
`output` and settling its row. `resultHistory` reads retained rows from `results` after the requested sequence, returning only the outcome and cursor for
prior `resultHistory` rows so page data is not recursively embedded. The high-water mark only increases, so a clock rollback
after nonce pruning cannot make a pruned command valid or executable again. An accepted control call whose driver returns an
error is recorded as `delivery-uncertain`; the session ends with `agentControlFailed`, and the host publishes that durable
state event. The controller's earlier `accepted` result remains historical; it learns the final state from the transcript.
The host never retries an uncertain call.

If an event write fails, the host MUST NOT publish an in-memory event with a sequence number it could not commit. It stops
the affected agent and holds the error transition until a store probe succeeds, then appends the error state and outbox row
atomically before publication. If the process restarts before storage recovers, ordinary recovery records
`hostRestarted`; no sequence is consumed by an unpublished event. The store cannot be written when SQLite reports it full,
read-only, busy or locked (after its `busy_timeout` of 5 s), or an I/O error. The probe is the tick's first write: the key
`probe_at_ms` in `meta`, in the transaction that also raises the high-water mark and removes expired nonces. If the probe
fails, the tick appends nothing and prunes nothing; the deletion of files runs apart from it (contracts/protocol.md,
"Outputs") and fails as well while the store cannot be written. Only after the probe commits does the host append, in
this order, the held refusals of commands (contracts/protocol.md, "Results"), the held error
transitions `state(error, storeUnavailable)`, and the held results of uploads whose ending transaction failed
(contracts/protocol.md, "Outputs"); `results` and `command_log` are pruned only after the probe committed. An item that fails again stays held. All of them are held in memory only: after a
restart the recovery ends the sessions `hostRestarted` and refuses the waiting `output` rows `hostRestarted`, and held
refusals of commands are gone.

**Host configuration** (persisted in step 3): accepted controllers (public keys), project map (identity to folder), start
validity and parallel-session limit. The skew tolerance is configured only when the store is created and persisted in `meta`;
it cannot be raised or changed during that store's lifetime, including after nonce pruning.

## Session

States and transitions:

```text
running ──question or approval opened──▶ waiting ──answered or closed──▶ running
running | waiting ──agent finished──▶ done
running | waiting ──agent crashed, stopped by error, host restarted without the agent──▶ error
```

`done` and `error` are final. A `stop` command ends the agent and the session goes to `done` with reason `stopped`.
`state_reason` names why for `error` (`crashed`, `hostRestarted`, `startFailed`, `storeUnavailable`, `agentControlFailed`). A copy has `parent_id` set (FR-011) by the
first valid `copy` line of its agent, which also appends `linked` (contracts/seams.md, "Host line format"). No command of
this spec creates a session with a parent; `NewSession.parent_id` is there for the adapters of later steps.

## Request

```text
open ──valid answer──▶ answered            (the first valid answer wins)
open ──answered at the machine──▶ answered (by the machine)
answered (by a controller, its answer not delivered yet) ──answered at the machine──▶ answered (by the machine; that answer is cancelled)
open ──session ends, interrupt, host restarts──▶ closed (reason: sessionEnded | interrupted | hostRestarted)
answered ──the answer was cancelled before it reached the agent──▶ closed (reason: interrupted | sessionEnded; not when an answer at the machine overtook it)
```

A request id is unique within its session. An answer is valid only for an `open` request of the session it names; any other
answer is refused (`notOpen` or `alreadyAnswered`).

## Events of a session

Appended in order, numbered from 1 without a gap, one number per event:

| `type`     | Body                                                                                                                       | When                                                                         |
| ---------- | -------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| `created`  | the session description; its `parentId` is the link at creation, a later link comes as `linked`                            | seq 1, always; `title` and `branch` at most 256 bytes each                   |
| `state`    | `state`, `reason`                                                                                                          | each change of state                                                         |
| `step`     | `kind` (`text`, `toolCall`, `toolResult`, `raw`), `text` (shortened), `outputId` null, `truncated`                         | each step of the agent                                                       |
| `request`  | `requestId`, `kind`, bounded `prompt`/`options` preview, `truncated`, `outputId` when truncated                            | a question or approval opens; prompt and options previews at most 2 KiB each |
| `answered` | `requestId`, `by` (controller key, or `machine`)                                                                           | the request was answered; a later `answered` of the same request supersedes  |
| `closed`   | `requestId`, `reason`                                                                                                      | the request closed without an answer                                         |
| `linked`   | `parentId`                                                                                                                 | the agent said the session is a copy, and the host accepted the link         |
| `input`    | `by` (controller key, or `machine`), `kind` (`instruction`, `interrupt`), `text` (shortened), `outputId` null, `truncated` | an instruction or interrupt was accepted, or text was typed at the machine   |

A shortened `step` or `request` always says so (`truncated: true`) and names the output it was cut from. Every event body is at most `MAX_RECOVERY_ITEM_BYTES` when it is built, so a recovery page can always carry it; a shortened
field ends at a UTF-8 boundary and is marked `truncated`. When the prompt or options preview of a question or approval
is shortened, the full UTF-8 JSON request (prompt and options) is stored as an `output` of
kind `request`; the event carries bounded previews and its `outputId`. The controller retrieves the whole body with the
`output` command, and does not offer an answer to a truncated request before it has done so. No event or result is altered without a truncation mark.

## Controller view (memory only)

Per session: `next_expected` (the sequence number that follows the last event applied; `next_expected - 1` is the `basis`
of an instruction written now, amendment 2026-12-22), a bounded buffer of events that
arrived ahead of a gap, and the list of applied events. `apply(event)` returns `Applied`, `Duplicate` or `Gap { from, to }`; a
gap becomes a `history` command for the range. The view is not persisted in this spec (design: the phone holds transcripts in
memory only). It compares its last applied sequence with `list` on (re)connect, every 30 seconds while connected and after each
detected gap.

## Test-only entities

`FakeAgent` (a script and the lines it produces), `InMemoryRelay` (messages with their delivery time, the fault settings, the
retention), `ManualClock`. See [contracts/seams.md](contracts/seams.md).
