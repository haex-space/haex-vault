# Tasks: Remote agent host core

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/protocol.md](contracts/protocol.md), [contracts/seams.md](contracts/seams.md), [quickstart.md](quickstart.md)

**Where**: all in this repository (haex-vault). Paths are relative to the repository root. `AH/` below stands for
`src-tauri/src/agent_host/`.

**Tests**: required (the constitution asks for tests with a behaviour change, and the spec's success criteria are tests).
Written first and seen to fail. Rust tests live in `*_tests.rs` files next to the module, never inline, registered in the
module with `#[cfg(test)] #[path = "x_tests.rs"] mod x_tests;` as `src-tauri/src/chat/peer/mod.rs` does.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open task.
Run every tool through `nix develop --command ...` from the checkout you work in, cargo included. Format every touched Markdown, JSON and TypeScript file with prettier from the worktree's
own directory before committing; run `cargo fmt` for Rust. Commits are Conventional Commits, English, short, with no tool
attribution lines. A pull request merges with rebase-merge or a merge commit, never squash. Each pull request is its own
topic branch in its own worktree. No touched file may end over 500 lines: split by responsibility before it does.

**Stories** (spec.md): US1 events arrive in order and without loss (P1) · US2 the host acts only on valid commands (P1) ·
US3 several sessions stay apart (P1) · US4 the transcript survives a restart and large output comes as a file (P2) · US5 the
spikes give evidence (P2).

## Pull requests

| PR  | Tasks                | Delivers                                                                                      |
| --- | -------------------- | --------------------------------------------------------------------------------------------- |
| A   | T001-T013            | The module, the protocol (envelope, validity, sequence) and the test infrastructure           |
| B   | T014-T023            | The store, the command intake, the agent seam, the fake agent, the host side of the harness   |
| C   | T024-T033            | Sessions, the outbox, the controller view, `list` and `history` (US1)                         |
| D   | T034-T040, T070-T072 | Questions, `output`, the write commands, the delivery queue and the refusal matrix (US2)      |
| E   | T041-T044            | Several sessions at once (US3)                                                                |
| F1  | T045, T048, T049     | Restart recovery and pruning in the tick (US4)                                                |
| F2  | T046, T050           | Large output fetched whole, inline or as an encrypted file (US4)                              |
| F3  | T047, T051, T052     | A store that cannot be written, and the US4 checkpoint                                        |
| G   | T061-T069            | The randomised runs, the ADR, the glossary, the unlisted-sender bound, close-out              |
| S   | T053-T060            | The spike notes (US5); each spike on its own throwaway branch, one pull request for the notes |
| H   | T073-T081            | Amendment 2026-12-22: an answer at the machine counts, outdated instructions are refused      |

A gates everything; B needs A; C needs B; D needs C (it uses the intake and the outbox); E and F need D. G needs all of A to F.
The spikes (S) need nothing of the code and can start now, in parallel with A; only T059 touches code (the size constants).

## Phase 1: Setup

- [x] T001 Create the module skeleton `AH/mod.rs` with the empty submodules of the plan's structure (`protocol/`, `host/`,
      `controller/`, and `#[cfg(test)] testing/`), and register `mod agent_host;` in `src-tauri/src/lib.rs` like the other
      modules (plan, Project Structure).
- [x] T002 [P] Write `AH/purity_tests.rs`: it reads the source files of `AH/protocol/`, `AH/host/` and `AH/controller/` and
      fails when one contains `tauri::`, `crate::chat`, `crate::sync`, `crate::state`, `crate::vault_gate`,
      `crate::storage` or a `haex_crdt::` path other than `haex_crdt::rusqlite`. Include a self-check that the scanner flags
      a sample string, so the test cannot pass by finding nothing (research R1).
- [x] T003 [P] Write the failing `AH/testing/rng_tests.rs`, then `AH/testing/rng.rs`: a small seeded generator (splitmix64)
      with `Rng::from_env_or(seed)` that reads `AGENT_HOST_SEED`, and a helper that prints the seed when a test fails
      (research R11). No new crate.

## Phase 2: Foundational (blocks every story)

**Protocol (PR A)**

- [x] T004 [P] Write the failing `AH/protocol/envelope_tests.rs`: every field round-trips; an envelope that does not parse, has a
      missing field, has a nonce that is not 128 bits of base64url, or has an unknown `v` is rejected by the parser (the
      intake drops and logs it); a supported command whose body does not fit its type is `malformed`; the message types and
      the `Reason` list are exactly those of `contracts/protocol.md`, including `startFieldNotAllowed`.
- [x] T005 Implement `AH/protocol/envelope.rs`: `Envelope`, `MessageType` (commands, events, `result`), `Reason`, parse and
      serialise as JSON (contracts/protocol.md).
- [x] T006 [P] Write the failing `AH/protocol/validity_tests.rs`: the maxima of the validity table per type; for a parseable
      envelope the checks run in the order `clockSkew`, `expired`, `validityTooLong`; the boundaries: accepted at expiry plus
      the tolerance, refused one millisecond later; issued-at ahead of the clock by the tolerance is accepted and by more is
      `clockSkew`; the start maximum follows the host's configured start validity; the check keeps no state and the host hands it `max(clock.now, time_high_water_ms)` (T017), so a clock that moves back does not accept an expired message.
- [x] T007 Implement `AH/protocol/validity.rs`, `AH/protocol/limits.rs` (`MAX_EVENT_BYTES` 6 KiB, `MAX_RECOVERY_ITEM_BYTES` 5 KiB, `OUTPUT_CHUNK_BYTES` 8 KiB,
      `MAX_SEALED_BYTES` 60 KiB, `STEP_TEXT_BYTES` 2 KiB, bounded session/result page limits, defaults: start validity 10 min, skew tolerance 2 min) and
      `AH/protocol/clock.rs` (`type Clock = Arc<dyn Fn() -> i64 + Send + Sync>`) (research R2, R6).
- [x] T008 [P] Write the failing `AH/protocol/sequence_tests.rs`: a tracker per stream (host events per session, results per
      recipient, commands per sender and session) returns `Applied`, `Duplicate` or `Gap { from, to }`; events and results
      must be gap-free and the controller repairs a result gap with `resultHistory`; the tracker buffers a bounded number of
      events that arrive ahead of a gap; for commands a gap is accepted; two senders on one session do not collide.
- [x] T009 Implement `AH/protocol/sequence.rs` (research R7).
- [x] T010 [P] Write `AH/protocol/seal.rs` (`PeerKey`, `Seal`, `Opened`, `SealError`) and the failing
      `AH/testing/test_seal_tests.rs`, then `AH/testing/test_seal.rs`: the sealed bytes do not contain the plaintext, `open`
      names the sender, a flipped byte fails, a message sealed to another party fails (contracts/seams.md).
- [x] T011 [P] Write `AH/protocol/relay.rs` (`Relay`, `Subscription`, `Delivered`) and the failing
      `AH/testing/manual_clock_tests.rs`, then `AH/testing/manual_clock.rs`: `advance` and `set` move the clock forwards and
      back.
- [x] T012 Write the failing `AH/testing/memory_relay_tests.rs`, then `AH/testing/memory_relay.rs` (needs T003, T011): store and
      forward; `subscribe` since a time; faults per test with a seed: delay (tokio paused time), drop, duplicate, reorder,
      offline windows, a retention after which it forgets; it never enforces message expiry (FR-020).
- [x] T013 Checkpoint: `agent_host::protocol` and `agent_host::testing` pass, `agent_host::purity` passes.

**Store, intake, agent seam (PR B)**

- [x] T014 [P] Write the failing `AH/host/store_tests.rs`: the schema of data-model.md is created and versioned in `meta`;
      `append_event` gives the next number of the session and writes the event and one outbox row per accepted controller in
      one transaction; `append_result` stores the body durably with the recipient's result sequence before publication; 50 concurrent appends to
      one session leave a gap-free sequence; `events_after` honours `after` and `limit`; a result body remains recoverable after
      its outbox row is accepted; a `(sender, nonce)` is recorded and removed only below persistent `time_high_water_ms`; after
      advancing the clock and pruning, rolling it back does not revive that nonce; a `command_log` row is written; the file is
      in WAL mode; `raise_time` lifts `time_high_water_ms` and never lowers it, `prune` removes `results` older than 30 days and read-only `command_log` rows (`list`, `resultHistory`, `history`, `output`) older than 30 days and keeps every other row, and a stored result for those four commands holds only the outcome and the cursor; `skew_tolerance_ms` is written once when the store is created, and opening the store with another value is rejected.
- [x] T015 Implement `AH/host/store.rs` through `haex_crdt::rusqlite` (one `Connection` behind a lock, calls on a blocking
      thread), with the table creation in `AH/host/store_schema.rs` (data-model.md, research R5). The file is opened at
      `<AppLocalData>/agent-host/host.db` by the caller; the store takes a path.
- [x] T016 [P] Write the failing `AH/host/config_tests.rs`, then `AH/host/config.rs`: `HostConfig` holds the accepted
      controllers, the project map (identity to folder), the start validity and the limit of parallel
      sessions; the skew tolerance is not a field of `HostConfig` but a parameter of creating the store (default 2 min,
      persisted in `meta`, never changed afterwards); the default start validity is the spec's 10 min; an unknown project identity resolves to nothing.
- [x] T017 [P] Write the failing `AH/host/intake_tests.rs` with a stub handler: the order of the pipeline is open the seal
      (a failure is dropped and logged), parse (an envelope that does not parse or has an unknown version is dropped and
      logged, with no result), sender on the list (`notAllowed`), the validity checks (`clockSkew`, `expired`,
      `validityTooLong`), the `(sender, nonce)` (`replay`), dispatch (a supported command with an invalid body is
      `malformed`); each parseable command gets one `result` sealed to its sender, numbered in that recipient's result
      sequence, and a `command_log` row; a message of an unknown type is logged and ignored, never fatal; validity uses
      `max(clock.now, time_high_water_ms)` so a clock rollback cannot make an expired message current, and the intake raises the mark at each incoming command; the nonce and the
      effect of a command are recorded in one transaction.
- [x] T018 Implement the intake in `AH/host/commands.rs` (a `Handler` trait, a registry of handlers by type, the results) and
      `AH/host/log.rs`.
- [x] T019 [P] Write the failing `AH/host/agent_tests.rs`: each line of the host line format parses to its output; a line that
      does not parse becomes `raw`; an end of lines without `finish` is a crash (contracts/seams.md).
- [x] T020 Implement `AH/host/agent.rs`: `AgentLauncher`, `AgentSession` (an `AgentDriver` that reads the lines and an `AgentControl` handle that delivers `answer`, `instruct`, `interrupt` and `stop`), `StartSpec`, the line parser.
- [x] T021 [P] Write the failing `AH/testing/fake_agent_tests.rs`, then `AH/testing/fake_agent.rs`: the `Script` builder of
      contracts/seams.md (`text`, `tool_call`, `tool_result`, `ask`, `pause`, `malformed_line`, `copy_of`, `finish`,
      `crash`); a `pause` holds until the test releases it; `ask` waits for `answer`.
- [x] T022 Write `AH/testing/harness.rs` (host side): a host with a store in a temporary directory, a `ManualClock`, an
      `InMemoryRelay`, a `TestSeal`, a `FakeAgent` launcher and a test controller identity; a helper that sends a command from
      a controller key.
- [x] T023 Checkpoint: `agent_host::host` (store, config, intake, agent) and `agent_host::testing` pass.

## Phase 3: User Story 1 - Events arrive in order and without loss (P1)

**Goal**: a controller's view of a session is the ordered, complete list of its events, each once, also after an absence
and with a misbehaving relay (FR-001 to FR-006, FR-011, FR-015, FR-020, FR-021).

**Independent test**: a scripted fake session of many steps; the controller goes offline in the middle and the relay
misbehaves; the controller returns; its list equals the host's transcript; a dropped control result followed by a later result is
repaired from retained results with the original sequence numbers.

- [x] T024 [P] [US1] Write the failing `AH/host/sessions_tests.rs`: creating a session mints an opaque id and the description of
      FR-011 and appends `created` as event 1; each line of the agent becomes a `step` event in order; `finish` ends the
      session `done`; a crash ends it `error` with reason `crashed`; a malformed line is a `raw` step and the session goes
      on; `title` and `branch` of the description are shortened at a UTF-8 boundary to 256 bytes and marked `truncated`, and no event body built from any script is over `MAX_RECOVERY_ITEM_BYTES`. Add `TITLE_MAX_BYTES`, `BRANCH_MAX_BYTES` (256 B each) and `REQUEST_PREVIEW_BYTES` (2 KiB) to `AH/protocol/limits.rs`.
- [x] T025 [P] [US1] Write the failing `AH/controller/view_tests.rs`: `apply` returns `Applied`, `Duplicate` or `Gap`; a gap
      yields a `history` request for the missing range; events that arrive ahead of a gap are applied in order once it is
      filled; events carried in a `history` result apply like live ones, by their original sequence numbers; a result gap yields
      `resultHistory` and its returned results fill the gap by original sequence; the list of a session is the events in order;
      the buffer is bounded.
- [x] T026 [P] [US1] Write the failing `AH/host/outbox_tests.rs`: an event or a result is stored first, then the outbox publishes
      one sealed copy per accepted controller (a result to its recipient only); a relay error retries with back-off (paused
      time) and the row stays; the row is removed after the relay took it; an outbox row whose envelope has expired (manual
      clock) is not published, the controller gets that event through `history` instead; a session runs to its end with the
      relay offline from the start, its transcript is complete, and the outbox flushes when the relay returns (constitution
      VII, research R10).
- [x] T027 [US1] Write the failing `AH/host/events_flow_tests.rs` for the acceptance scenarios 1 to 6 of US1: 20 steps arrive in
      order once; with the controller offline during steps 9 to 15 (the question of step 8 answered) its comparison with `list` shows the gap and `history` after its last applied event gives exactly the missing ones and then the live ones; duplicates
      and reordering change nothing; a dropped event 12 is noticed at 13 and repaired by `history`; a dropped final event is found by the `list` comparison although no later event arrives; a control result
      dropped before a later result is repaired by `resultHistory` with original sequence numbers; a controller away longer than
      the relay's retention still gets everything from the store. Add: after the manual clock has passed the
      validity of the original event envelopes (30 days), `history` still returns them, inside a fresh `result` envelope.
- [x] T028 [US1] Implement `AH/host/sessions.rs`: session creation, the reading of the agent's lines into events, the state
      changes of data-model.md, one task per session.
- [x] T029 [US1] Implement `AH/host/outbox.rs`: publish from the outbox with retry and back-off; the agent and the store never
      wait for the relay.
- [x] T030 [US1] Implement `AH/controller/view.rs`: the per-session view of data-model.md, over `protocol/sequence.rs`.
- [x] T031 [US1] Implement the handlers `list` (stable-cursor pages of all retained sessions, including ended sessions,
      and last sequence numbers), `resultHistory` (bounded pages of retained results after a recipient sequence), and
      `history` (events after N, with a limit, within the size limits; `unknownSession` for an unknown session and
      `rangeBeyondLatest` when N exceeds its latest sequence) in `AH/host/handlers_read.rs` and register them in the intake.
      Cap event bodies, result bodies and list entries at `MAX_RECOVERY_ITEM_BYTES`; every serialized recovery envelope MUST
      fit `MAX_EVENT_BYTES`, including a one-item first page, and each page MUST advance when more items remain. A `history`
      answer carries its events inside a fresh `result` envelope with current validity and each event's original sequence
      number; result bodies remain recoverable by `resultHistory` after relay acceptance; the host never republishes an expired
      event envelope as current.
- [x] T032 [US1] Extend `AH/testing/harness.rs` with a controller that subscribes to the relay, keeps a `View` per session,
      pages through every `list` result and compares each retained session's last applied sequence with its latest sequence
      on (re)connect, every 30 seconds while connected (a parameter the manual clock drives) and after each detected gap,
      and asks for missing ranges even when the final event was dropped; make T027 pass.
- [x] T033 [US1] Checkpoint: `agent_host::host::events_flow`, `outbox`, `sessions` and `agent_host::controller` pass.

## Phase 4: User Story 2 - The host acts only on valid commands (P1)

**Goal**: a stale, replayed, unauthorised or misdirected command has no effect, a valid one has it exactly once, and every
command gets a result with a reason and a log row (FR-002 to FR-004, FR-007 to FR-010, FR-012, FR-013 for the delivery
queue, and the request part of FR-016 and FR-017).

**Independent test**: a matrix of commands against the manual clock, one case per row of the validity table and per refusal
reason, each checked for "no effect" or "effect exactly once".

- [x] T034 [P] [US2] Write the failing `AH/host/requests_tests.rs`: a request is `open`, then `answered` or `closed`; the first
      valid answer wins and a second is `alreadyAnswered`; an answer to a closed request is `notOpen`; an answer that names
      another session's request id is `notOpen`; the `answered` event is appended; the session is `waiting` while a request is
      open and `running` after; a 5 KiB prompt and 5 KiB of options give previews of 2 KiB each, marked `truncated`, with the whole request stored as an output whose `outputId` the event carries; `output` chunks of at most `OUTPUT_CHUNK_BYTES` reassemble to the stored request, an unknown `outputId` is `malformed` and an offset past the end gives an empty chunk; a request that fits is not marked and has no `outputId`.
- [x] T035 [P] [US2] Write the failing `AH/host/handlers_write_tests.rs`: `start` with a known project starts a session;
      an unknown project is `unknownProject`; a path or command line in the body is never passed on (the `StartSpec` holds
      only the folder the host resolved); the limit of parallel sessions gives `limitReached`; `instruction` reaches the
      agent's `AgentControl` once; `interrupt` closes open requests with `interrupted`; `stop` ends the session `done` with reason
      `stopped`; `answer` calls `AgentControl::answer` once; an accepted command is logged `accepted-pending` in the acceptance transaction and `accepted` when the control call returns, and a control error records `delivery-uncertain`, ends the session with `agentControlFailed` and publishes that state event without a retry.
- [x] T036 [US2] Write the failing `AH/host/commands_matrix_tests.rs`: a table of at least 30 rows, one per row of the validity
      table and per refusal reason: the boundaries of start (9 min 59 s accepted, 10 min 01 s `expired`, with a tolerance of
      zero), the boundaries of the 24 h rows, `clockSkew`, `validityTooLong` for an unexpired overlong `start` and for an
      answer, expired-overlong `start` returns `expired`, `startFieldNotAllowed` for path/command-line fields, `replay` for
      the same sender (also after the store was reopened) and the same nonce from another sender accepted, `malformed` for a
      supported command with an invalid body, `unknownSession`, `rangeBeyondLatest`, `notOpen`, `alreadyAnswered` with two controllers,
      `notAllowed`, `unknownProject`, `storeUnavailable` (a store that refuses writes), `limitReached`; each row asserts no effect and a local log row; for `storeUnavailable`, restore writes
      and run the tick, whose probe appends the held refusal, before asserting the delayed refusal result and durable log row. Each refused row asserts no effect; each accepted row asserts
      exactly one effect. Test that `list` rejects limits outside 1..=32 and
      `resultHistory` rejects limits outside 2..=32; each stops a page at `MAX_EVENT_BYTES`. Two more rows: an envelope that
      does not parse, or has an unknown version, is dropped and logged and gets no result; a message of an unknown type is
      logged and ignored.
- [x] T037 [US2] Implement `AH/host/requests.rs`: the request lifecycle of data-model.md in one transaction with the event; a shortened prompt or options preview
      stores the whole request as request output, and a bounded marked request event points to them. Implement the storage and chunk
      reading of `AH/host/outputs.rs` (by `substr` on the blob) and the `output` handler, which T050 extends to step output.
- [x] T038 [US2] Implement the handlers `start`, `answer`, `instruction`, `interrupt`, `stop` in `AH/host/handlers_write.rs`,
      with the project lookup through `HostConfig` and the parallel limit; each accepted effect is handed to the control queue
      (T071), which owns the log transitions and the `delivery-uncertain` path (T035).
- [x] T070 [P] [US2] Write the failing `AH/host/control_queue_tests.rs`: `answer` and `instruction` of one session reach the
      agent one at a time in the order they were accepted, while the intake goes on accepting commands; `interrupt` and `stop`
      are delivered while a control call of the session is still running, and the commands still waiting are cancelled and
      logged `cancelled`; a cancelled `answer` closes its request (`interrupted` or `sessionEnded`); the 33rd waiting command
      is refused `limitReached` with no effect, while `interrupt` is still accepted; after `stop`, `instruction` is `notOpen`;
      a failing control call cancels the commands still waiting and ends the session `agentControlFailed`, but not when an
      `interrupt` or `stop` was delivered while it ran; the end of a session cancels what waits; a slow agent of one session
      does not delay the queue of another.
- [x] T071 [US2] Implement `AH/host/control_queue.rs`: one bounded queue and one worker per session, a priority path for
      `interrupt` and `stop`, the log transitions `accepted-pending` → `accepted`, `delivery-uncertain` or `cancelled`; add
      `CONTROL_QUEUE_LEN` (32) to `AH/protocol/limits.rs`; the write handlers of T038 hand their effects to it after commit.
      Extend `AH/testing/fake_agent.rs` with a gate that holds `answer` and `instruct` until the test releases it and an
      injected error for the next control call.
- [x] T072 [US2] In `AH/controller/view.rs` and its tests, a request marked `truncated` is not answerable until its output
      was fetched and reassembled (`View::answerable`); the test controller fetches it with `output`.
- [x] T039 [US2] Register the write handlers in the intake, apply the configured start validity, and make T034 to T036 and T070 pass.
- [x] T040 [US2] Checkpoint: `agent_host::host::requests` (with its `output` cases), `handlers_write`, `control_queue`,
      `commands_matrix` and `agent_host::controller` pass.

## Phase 5: User Story 3 - Several sessions stay apart (P1)

**Goal**: one host runs several sessions with their own ids, numbers and questions, and nothing of one is taken for another
(FR-011 to FR-013).

**Independent test**: three fake sessions in parallel with interleaved events and questions; each session's view checked on
its own; cross-session answers refused.

- [x] T041 [P] [US3] Write the failing `AH/host/multi_session_tests.rs`: three parallel sessions interleave on the relay and the
      controller reconstructs each separately; an answer with session A and B's request id is refused; a state change of B
      reaches the controller while a long `history` of A is still being served; a copy made by the fake agent has its own
      id and `parent_id`, `list` shows the link and its transcript has `linked`; the limit of parallel sessions holds. The
      copy rules (unknown parent, the session itself, a second line, a cycle) in `AH/host/copies_tests.rs`, the fairness of
      the outbox in `AH/host/outbox_tests.rs`.
- [x] T042 [US3] Make `AH/host/sessions.rs` and the outbox (`AH/host/store/outbox.rs`, the `DUE` query) serve sessions
      independently: ordering per session only, no head-of-line blocking across sessions in the outbox or in `history`.
- [x] T043 [US3] Support the copy: the fake agent's `copy_of` emits a `{"t":"copy","parentSession":"<UUID>"}` metadata line;
      the host takes the first one of a session without a parent if the parent is another session on this host and the
      link makes no cycle, sets `parent_id` and appends `linked` in one transaction; any other `copy` line is a `raw` step
      (`AH/host/copies.rs`, `AH/host/session_store.rs`, `AH/host/sessions.rs`, `AH/protocol/envelope.rs`).
- [x] T044 [US3] Checkpoint: `agent_host::host::{multi_session,copies,outbox}` pass.

## Phase 6: User Story 4 - The transcript survives a restart, and large output comes as a file (P2)

**Goal**: nothing is lost or reused across a restart; a large output is stored whole and fetched whole, inline or as an encrypted file; a store that
cannot be written is never silent (FR-014 to FR-018).

**Independent test**: restart the host at random points of a scripted session; fetch a large output as a file, decrypt it
and compare bytes.

- [x] T045 [P] [US4] Write the failing `AH/host/restart_tests.rs`: after reopening the store every earlier event is there and
      the next event continues the sequence; a session whose agent cannot be reattached ends `error` with reason
      `hostRestarted`; its open requests are closed with `hostRestarted` and the `closed` events are appended; a controller
      that returns learns it through `history`; a used `(sender, nonce)` is still refused after the restart; a restart while
      an accepted command is being delivered to the agent (the control call has not returned) ends the session `error` with
      reason `hostRestarted` and the command is not delivered again; with one call running and two commands queued at the restart, all three are logged
      `delivery-uncertain`.
- [x] T046 [P] [US4] Write the failing `AH/host/output_tests.rs`: a 10 MB result is stored whole in `outputs`; the `step` event
      carries at most `STEP_TEXT_BYTES` of text, `truncated: true` and the `outputId`; `output` of an output of at most
      `OUTPUT_INLINE_BYTES` gives `bytes` and uploads nothing; `output` of the 10 MB output gives `size`, the plaintext
      `sha256` and `file`, and the file from `testing::InMemoryBlobStore`, decrypted with the chat's reader
      (`chat::peer::files::crypto::decrypt` with `file.key` and the plaintext `sha256`), equals the original bytes; the
      writer of `AH/host/hxcf.rs` gives the same bytes as the chat's `Encryptor` for the same key and prefix; a second
      `output` and one sent while the upload is held each get exactly one result with the same reference and there is one
      `put`; the `results` row of an `output` holds no `bytes`, `file` or key; the `output` result may follow the result of
      a later command; log rows go from `accepted-pending` to `accepted`. A failed `put` gives every waiting fetch one result
      refused `blobUnavailable` (log `refused`), and the next fetch redoes the upload with the same `sha256`. A restart while
      the upload is held gives one result refused `hostRestarted` (log `refused`, not `delivery-uncertain`), and the fetch
      after the restart redoes the upload with the same key and `sha256`. 24 hours after the first upload attempt the tick
      deletes the file by place and hash, also one whose upload never ended, and clears the reference; it skips an upload
      that is running; a failed delete is retried at the next tick; the next `output` uploads anew with a new key and hash,
      and a fetch after the 24 hours whose delete fails is refused `blobUnavailable`. An output over `OUTPUT_MAX_BYTES` is
      stored cut and its result says `truncated`. No event and no sealed message exceeds its limit; `history` of an ended
      session from N returns all events from N. The rig fetches a shortened request with one `output` and decrypts a file
      with the chat's reader (T037's chunk loop goes).
- [x] T047 [P] [US4] Write the failing `AH/host/store_failure_tests.rs`: when the store refuses writes, a `start` is refused
      as `storeUnavailable`; a running session's agent is stopped and the failure is recorded locally; no event is published
      before its body and sequence are committed. After a probe write succeeds, the `state(error, storeUnavailable)` event
      and outbox row commit atomically before publication. If the host restarts first, recovery emits `hostRestarted` without
      reusing a sequence number; starts are accepted again after the probe succeeds. When the transaction that ends an
      upload cannot commit, the results of its waiting fetches follow the delayed-result rule and the tick still deletes the
      file by its stored hash. While the store cannot be written, a command of a sender that is not accepted is only logged,
      the same `(sender, nonce)` is held once, and at most `MAX_HELD_RESULTS` refusals are held (one more gets no result and
      no log row). A tick whose probe fails appends nothing and keeps everything held. The tick appends the held refusals,
      then the error transitions, then the upload results. A restart before the store is writable loses the held refusals
      (no result, no log row). `StoreError::is_unavailable` maps SQLite FULL, READONLY, BUSY, LOCKED, IOERR and CANTOPEN and
      an I/O error, and nothing else. The test store refuses writes through `PRAGMA query_only` (a test-only switch of
      `AH/host/store.rs`).
- [x] T048 [P] [US4] Write the failing `AH/host/nonce_tests.rs`: a `(sender, nonce)` is kept until its `expires_at` plus the
      persisted store skew tolerance and then removed; the tolerance is fixed for that store's lifetime, so raising it after
      nonce pruning is rejected; the table stays bounded over many commands (the manual clock moves a day); the same nonce
      from another sender is a different command; a clock set back does not purge a nonce early; `results` older than 30 days and read-only `command_log` rows older than 30 days are removed while mutating and refused rows stay.
- [x] T049 [US4] Implement the recovery in `AH/host/sessions.rs` (`recover` when the host opens): sessions that are not final end
      `error` with `hostRestarted`, their open requests close, the events are appended. Recovery sets every `accepted-pending` command (logged by T038, whether it was running or still queued) to `delivery-uncertain` and never delivers it again; the outcomes `accepted-pending`, `accepted`, `refused`, `delivery-uncertain` and `cancelled` are those of `command_log` in `specs/114-remote-agent-host-core/data-model.md`.
- [x] T050 [US4] Extend `AH/host/outputs.rs` (T037) to step output: the result stored whole and the shortened `step` with its
      `outputId`; apply `MAX_RECOVERY_ITEM_BYTES` to every event body and `MAX_EVENT_BYTES` and `MAX_SEALED_BYTES` to the envelope when an event is built.
      Replace the chunked `output` by the whole fetch of contracts/protocol.md, "Outputs":
      `OUTPUT_INLINE_BYTES` and `OUTPUT_MAX_BYTES` replace `OUTPUT_CHUNK_BYTES` and its compile-time checks in
      `AH/protocol/limits.rs`; `OutputBody` keeps only `outputId`, and the reasons `blobUnavailable` and `hostRestarted` join
      `Reason` (`AH/protocol/envelope.rs`, its tests); the HXCF v1 writer in `AH/host/hxcf.rs`; the `BlobStore` seam, the
      upload runner with its in-memory waiting fetches and the deletion in `AH/host/blobs.rs`, and `AH/testing/memory_blobs.rs`
      injected through `AH/testing/harness.rs`; a deferred reply in `AH/host/commands.rs` (accepted and logged
      `accepted-pending` with its nonce, no result until the upload ends); the `file_*` and `plain_sha256` columns of
      `outputs` and the `nonce` of `command_log` with `SCHEMA_VERSION` 3 in `AH/host/store_schema.rs` (development stores
      are not migrated); the recovery of T049 refuses waiting `output` rows before it settles the others; the tick starts
      the deletion apart from its clock and prune work; `output` log rows are pruned after 30 days whatever their outcome;
      the T034 chunk assertions of `AH/host/requests_tests.rs` and the rig's fetch in `AH/testing/controller_rig.rs` move to
      the whole fetch.
- [x] T051 [US4] Implement the write-failure path in `AH/host/sessions.rs` and `AH/host/commands.rs`, and add the durable
      recovery rule to `specs/114-remote-agent-host-core/data-model.md` (never publish an uncommitted event):
      `StoreError::is_unavailable` and the probe in `AH/host/store.rs`, `MAX_HELD_RESULTS` (256) in
      `AH/protocol/limits.rs`, the held refusals in `AH/host/held.rs`, the held
      error transitions in `AH/host/sessions.rs`, the held upload results in `AH/host/blobs.rs`, and the tick's order of
      data-model.md (probe, then refusals, error transitions and upload results; pruning only after the probe; the deletion of files apart).
- [x] T052 [US4] Implement the nonce removal and the pruning of `results` and read-only `command_log` rows in `AH/host/store.rs` (done; the tick runs it since F1); checkpoint: `agent_host::host::restart`, `output`,
      `store_failure` and `nonce` pass.

## Phase 7: User Story 5 - The open questions of the design get evidence (P2)

**Goal**: each of the six questions has a written note with a verdict (FR-022). The operator's own setup is needed; probe code
is throwaway, on a branch `spike/114-<n>`, named in the note by commit, never merged; a note holds no address, key, token or
secret log (constitution I, research R12).

**Independent test**: a reviewer reads a note and decides whether the design assumption stands, without repeating the spike.

- [x] T053 [US5] S6, the reuse assessment of the chat transport: done with the plan, in `research.md`.
- [x] T054 [P] [US5] S1, relays: a probe over `nostr-sdk` on `spike/114-1` that publishes sealed events of growing size and rate to
      the relays named in the environment and reads them back with a second client; record the round-trip time, the largest
      event accepted, the rate before throttling, whether an expiration mark is honoured and whether non-stored events pass;
      write the note under S1 in `specs/114-remote-agent-host-core/research.md`.
- [x] T055 [P] [US5] S2, Claude Code hooks: with the installed version, a hook script that waits a set time before answering a
      permission request, in a session started by hand and one in VS Code; then a stop hook that returns an instruction;
      record the time limit, what the agent does after it, and whether the payload carries the session id; write the note
      under S2.
- [x] T056 [P] [US5] S3, background resume: with an open and a closed session, `claude --bg --resume <id>` and
      `claude agents --json`; record whether it continues the session or starts a copy and what the listing shows; write the
      note under S3.
- [x] T057 [P] [US5] S4, Codex attach: start `codex app-server` with a listen address, attach the TUI with `--remote`, then a
      second client and the VS Code extension; record what attaches; write the note under S4.
- [x] T058 [P] [US5] S5, Doze on Android (measurement only): a throwaway build on the operator's phone that holds a relay
      subscription and logs connection state and the time a published event takes to arrive, with the screen off for 10
      minutes and for an hour, with and without a foreground service; write the note under S5 and point the separate
      background spec at it.
- [x] T059 [US5] Fold the result of S1 into `AH/protocol/limits.rs` and research R6, and re-run the size tests (T046).
- [x] T060 [US5] Add the verdict table (the design stands, changes or is blocked) above the spike notes in `research.md`, and
      correct `docs/plans/2026-12-05-remote-agent-host-design.md` where a verdict changes it.

## Phase 8: Polish and cross-cutting

- [x] T061 Write `AH/randomised_tests.rs`, seeded through `AGENT_HOST_SEED`, using the production SQLite store backed by
      temporary files and a deterministic in-process relay: SC-001 (1,000 runs of a scripted session with the
      relay duplicating, reordering, dropping and going offline at random; the controller's list per session equals the host's
      transcript), SC-002 (a controller away during 10,000 events catches up, each event once), SC-005 (100 restarts at
      random points by closing and reopening the same database file: no sequence number reused, no event lost, no used
      `(sender, nonce)` accepted again).
- [x] T062 Run the whole suite once (`--no-default-features`, as in the quickstart) with its file-backed SQLite test stores
      and note the time in the pull request: it MUST finish in under a minute with no network and no waiting in real time
      (SC-007); if it does not, remove real-time waits or optimize the tests without replacing the production store.
- [x] T063 Write the ADR `docs/adr/<next free number>-remote-agent-host.md` (0030 is taken by the WebAssembly extension backends; the next free one was 0031 at the time of writing) (status proposed; the format of ADR 0005): the transport is
      Nostr, the host holds its own key pair and only the vault's public key, who may command it is decided by the signed
      device list, a host is not a linked device, a start command is short-lived, and a large output leaves the host only
      on demand, encrypted, for 24 hours (research R13). Link the design document and this spec.
      Check the next free number first.
- [x] T064 Add to `CONTEXT.md` the terms **Agent host**, **Controller**, **Host session** (a run of an agent; say how it differs
      from the **Active Session**, the **Sitzung (wm session)** and the vault session, and mark "session" alone as to avoid; the code and the wire keep the name `session`),
      **Request** (an open question or approval; point at the **Rückfrage** it mirrors) and **Control stream**.
- [x] T065 If `src-tauri/src/local_data/` exists on the base branch, register the folder `agent-host/` there as a **protected**
      kind (deleting the file would forget the nonces, research R5); otherwise add a line to
      `specs/112-device-local-data/plan.md` that this registration is due when it lands.
- [x] T066 Implement a runnable harness test `agent_host::testing::quickstart` for the end-to-end quickstart scenario; run each
      command of `quickstart.md` and fix what the document says where it differs; run the manual scenario.
- [x] T067 Run `cargo fmt --check`, `cargo clippy --no-default-features --lib --tests` (fix warnings in `AH/`; older warnings elsewhere are not this task),
      `agent_host::purity`, `pnpm exec prettier --check` on the touched Markdown and JSON, and check that no touched file
      ends over 500 lines.
- [x] T069 Bound what a sender that is not on the list can cost the host. Today `notAllowed` writes a sealed result, an outbox
      row, a result-stream entry and a `command_log` row per command (T017, FR-009), and FR-010 keeps every refusal until the
      person deletes it, so an unlisted sender can grow the store without limit. First amend FR-009 and FR-010 (through a
      clarify round, with a cap per sender for results and log rows and what happens beyond it, for example one coalesced
      log row with a count and no further result), then implement it in `AH/host/commands.rs` and `AH/host/store.rs` and
      test it in `AH/host/intake_tests.rs` (a flood from an unlisted sender stays under the cap; a listed sender is not affected).
      Do this before T068.
- [x] T068 Close out: tick the tasks, set the status of `spec.md`, and list in the pull request what is left for the design's
      steps 2 to 6 (the production seal and the ratchet's extraction, the Nostr adapter, the adapters of the real CLIs, pairing).

## Phase 9: Amendment 2026-12-22 - answer at the machine, outdated instructions (US2)

Spec FR-012a, FR-012b, US2 scenarios 10 to 12; contracts/protocol.md "Outdated instructions" and rules 12 to 14;
contracts/seams.md host lines `answered` and `input`. Needs everything of A to G merged (it is).

- [ ] T073 [P] [US2] Write the failing tests in `AH/host/agent_tests.rs`: `{"t":"answered","request":"r1"}` and
      `{"t":"input","text":"..."}` parse to their lines; a line missing `request` or `text` is a `raw` step. Extend
      `AH/testing/fake_agent.rs` with `answered_at_machine(request)`, `typed_at_machine(text)` and a control that answers
      `AlreadyAnswered` on request.
- [ ] T074 [P] [US2] Write the failing `AH/host/machine_answer_tests.rs` (needs the fake agent part of T073): an open request answered at the machine emits
      `answered` with `by: "machine"`, the session goes back to `running`, and a later controller `answer` is
      `alreadyAnswered` (scenario 10); a controller `answer` still queued behind a slow call is cancelled by the machine's
      answer, is logged `cancelled`, never reaches the agent, and a second `answered` by the machine follows (scenario 11);
      an `answered` line while a controller `answer` is being delivered, and an `answer` the agent refuses with `AlreadyAnswered`, leave the request answered by the machine, not closed; that `answer` is `cancelled` and the session goes on, not `agentControlFailed`; an `answered` line for a closed, unknown or delivered request is a `raw` step.
- [ ] T075 [P] [US2] Write the failing `AH/host/outdated_tests.rs` (needs the fake agent part of T073): an `instruction` whose `basis` lies before an `input`
      or `answered` event of another controller or of the machine is `outdated` with `data.since`, spends its nonce and
      never reaches the agent; agent output and the sender's own input above `basis` do not refuse it (scenario 12); a
      `basis` above the latest event is `rangeBeyondLatest`, a missing one `malformed`; `interrupt` and `stop` are never
      outdated; an accepted `instruction` and `interrupt`, and an `input` line, each append one `input` event (an interrupt's before its `closed` events, and an instruction's still counting after it was cancelled), the text
      shortened with `truncated` and an `outputId` above the cap.
- [ ] T076 [US2] Implement the lines in `AH/host/agent.rs` (`Line::Answered`, `Line::Input`) and `AgentError::AlreadyAnswered`
      (T073 passes).
- [ ] T077 [US2] Implement the `input` event: `MessageType::Input` in `AH/protocol/envelope.rs`, its body built and capped like a
      step's, appended by `AH/host/handlers_write.rs` for an accepted `instruction` and `interrupt` and by the session
      driver for an `input` line.
- [ ] T078 [US2] Implement the answer at the machine in `AH/host/requests.rs` and `AH/host/control_queue.rs`: take the line,
      cancel the overtaken queued `answer` in the same transaction, map `AlreadyAnswered` to `cancelled` (T074 passes).
- [ ] T079 [US2] Implement `basis` and `outdated` in `AH/host/commands.rs` and `AH/host/handlers_write.rs`, `Reason::Outdated`
      in `AH/protocol/envelope.rs` and add `outdated` to the list under "Reasons" in contracts/protocol.md (T075 passes); add the new rows to `AH/host/commands_matrix_tests.rs` so SC-003 covers
      `outdated`.
- [ ] T080 [US2] In `AH/controller/view.rs` and its tests: the `basis` of an instruction written now is the last applied
      event, and the last `answered` of a request is the one that counts.
- [ ] T081 Close-out: run the whole agent host suite (SC-007 under one minute) and clippy; mark FR-012a and FR-012b built in
      the spec's status line; check every touched file stays under 500 lines.

## Dependencies and order

- **Setup (T001-T003)** first. **Foundational (T004-T023)** blocks every story: protocol and test infrastructure (A), then store,
  intake and agent seam (B).
- **US1** needs A and B. **US2** needs US1 (the intake, the outbox and the sessions are used by the write handlers). **US3**
  and **US4** need US2 (they extend sessions and the intake). US3 and US4 do not depend on each other.
- **US5 (spikes)** has no dependency on code and starts at any time; T059 needs T046 and T054.
- **Polish** needs all stories; T061 needs US4 for restarts.
- Inside a story: tests first and seen to fail, then the implementation, then the checkpoint.

### Parallel examples

- After T001: T002 and T003 together.
- Protocol tests T004, T006, T008, T010, T011 are five different files and can be written together; their implementations
  T005, T007, T009 are independent of each other too.
- In B: T014, T016, T017, T019 and T021 are different files and can be written together.
- US1 tests T024, T025, T026 together; US2 tests T034, T035, T070 together; US4 tests T045 to T048 together.
- The five spikes T054 to T058 are independent of each other and of the code.

## Implementation strategy

1. **Smallest useful slice**: Setup, Foundational and US1 (PRs A to C). A host streams a fake session to a controller that
   catches up after an absence over a misbehaving relay: the reason for the transport is demonstrated.
2. **Then the security core**: US2 (PR D). Nothing real is attached before the validity rules and the refusal matrix pass.
3. **Then US3 and US4** (PRs E and F), in either order.
4. **Spikes in parallel from the first day**: S1 can lower the constants of T007 and S2 to S4 decide the shape of steps 2 and
   5 of the design; none blocks PRs A to F.
5. **Last**: the randomised runs, the ADR, the glossary, close-out (PR G). Before the design's step 4 (a phone showing real
   agents): the production seal and the ratchet's extraction, which this spec names and does not build.
