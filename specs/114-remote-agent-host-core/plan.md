# Implementation Plan: Remote agent host core

**Branch**: `docs/114-remote-agent-host-core` | **Date**: 2026-12-05 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/114-remote-agent-host-core/spec.md`

## Summary

A new module `agent_host` in the app crate holds the core of the remote agent host: a message protocol with a sealed
envelope (session id, per-session sequence number, nonce, issued-at, expiry), a session model, and a transcript store on the
machine. It is built against four seams (clock, seal, relay, agent) so that every rule is tested with a fake agent and an
in-memory relay, on a clock the tests control, with no network and no real CLI. Events are numbered gap-free per session and the controller catches up from the host's store; per-recipient result bodies
remain available after relay acceptance so a controller can repair control-stream gaps; session and result listings are paged
to protocol limits. Commands are deduplicated by sender and nonce, checked against a persisted monotonic clock high-water mark
for expiry and maximum validity, and refused with a reason; every command is logged. Sending never blocks the agent: events
are stored first and published from an outbox. The six spikes of the design are answered in [research.md](research.md); the
reuse assessment of the chat transport (S6) is done and shapes the decision on sealing: this spec ships a test seal and the
seam, and names the production seal and its order of work. Nothing is built that no test of this spec can reach.

## Technical Context

**Language/Version**: Rust 2021 (rust-version 1.95) in `src-tauri`. No frontend, no TypeScript, no generated bindings.

**Primary Dependencies**: Existing only. `tokio` (tasks, channels, paused time in tests), `serde` and `serde_json`,
`thiserror`, `uuid`, and `haex_crdt::rusqlite` for the transcript store (the app already re-exports it with SQLCipher
bundled; a file opened without a key is plain SQLite). The test seal and the in-memory relay use no crate. No new crate
(research R5).

**Storage**: One SQLite file per device, `<AppLocalData>/agent-host/host.db`, WAL ([data-model.md](data-model.md)). Not the
vault database, never synced. The `agent-host` directory is private: mode `0700` on Unix, and a protected owner-only
Windows DACL. The database is mode `0600` on Unix and has an owner-only DACL on Windows; SQLite sidecars inherit the
private directory permissions, and any pre-existing sidecars are tightened before the database opens.

**Testing**: `cargo test --no-default-features --lib agent_host` (the module needs neither llama.cpp nor the voice stack; CI runs both feature sets); `*_tests.rs` next to their modules, included with `#[path]` as in
`chat/peer/`; a shared harness in the test-only `testing/` directory; a seeded generator for the randomised runs; tokio paused
time for delays, a `ManualClock` for wall-clock expiry (research R2, R11). No e2e scenario: there is no transport or
interface to drive yet.

**Target Platform**: Linux, macOS, Windows for the host; the controller side of the protocol is plain Rust and also builds
for Android because it is the same crate. The host uses platform-specific file permissions to keep its transcript store
private.

**Project Type**: A module of the Tauri app crate, kept free of Tauri and vault types so that step 6 can lift it into a crate
(research R1).

**Performance Goals**: The suite runs in under one minute (SC-007), including 1,000 randomised runs and a 10 MB output; no
test waits in real time. The store appends an event in one transaction; at the rates of an agent (a few events a second) this
is not a limit.

**Constraints**: Sending never blocks local work (constitution VII, research R10). No event exceeds `MAX_EVENT_BYTES` and no
sealed message `MAX_SEALED_BYTES` (research R6). A restart loses no event and reuses no sequence number or nonce (SC-005).
The wire form is version 1 and a receiver refuses an unknown version.

**Scale/Scope**: A handful of sessions per host at once, thousands of events per session, outputs up to tens of megabytes. One
host, a few accepted controllers.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

Against `.specify/memory/constitution.md` (version 1.4.0):

- **I. No secrets in git**: Pass. An output fetched as a file leaves the host encrypted, with its key only inside the sealed
  result, and is deleted after 24 hours (research R13); recorded in the ADR of T063. Nothing in the spec, plan or notes holds a key, token or address. The spikes read relay
  addresses from the environment and write none down (research R12). The host's transcripts may hold source code and secrets;
  they live on the machine and are never synced or committed.
- **II. No local absolute paths in versioned config**: Pass. Every path in the plan is repository-relative or an
  `<AppLocalData>` placeholder; no configuration is committed.
- **III. Project identity is device-independent**: Applies. The `project` of a start command is a git remote identity or an
  opaque id, never a path; the host resolves it locally and the folder never crosses to the controller (research R9).
- **IV and V. Pinned references, opt-in sources**: Not touched; no external harness content is consumed.
- **VI. Self-modifying instructions are review-gated**: Not touched here. Step 5 installs hooks into the agents' settings;
  that change MUST be proposed for review, never written silently. Recorded for that step.
- **VII. Relay unavailability never blocks local work**: Applies. Store first, publish from an outbox, the agent never waits;
  a test runs a whole session with the relay offline (research R10). A blob server that is down refuses only the fetch of a
  large output (`blobUnavailable`); the session and its events go on (research R13). A request whose whole body is over
  `OUTPUT_INLINE_BYTES` cannot be answered until the server is back, because a controller must fetch it first (rule 9).
- **VIII. No concealment instructions**: Pass. The host passes agent output on as it is; a shortened result is always marked
  (`truncated`) and names the output it was cut from, so nothing is hidden by shortening.
- **Development Workflow**: Pull requests from topic branches, rebase-merge or merge-commit, never squash; Conventional
  Commits; Prettier on every Markdown and JSON file touched. Decisions that materially affect the principles get an ADR: the
  choice of Nostr and the trust model of the host (the design document's sections 2 and 5) are recorded as an ADR in this
  spec's tasks, not left in a plan only.

**Pass**, before Phase 0 and after the design of Phase 1. No entry in Complexity Tracking.

## Project Structure

### Documentation (this feature)

```text
specs/114-remote-agent-host-core/
├── plan.md              # this file
├── research.md          # decisions R1-R12 and the spike notes S1-S6
├── data-model.md        # the transcript store, sessions, requests, events, the controller view
├── quickstart.md        # how to run the checks and see it work
├── contracts/
│   ├── protocol.md      # the envelope, streams, validity, commands, results, reasons
│   └── seams.md         # clock, seal, relay, agent, the host line format, the fake agent script
├── checklists/requirements.md
└── tasks.md             # from the next step, not from this command
```

### Source Code (repository root)

```text
src-tauri/src/agent_host/
├── mod.rs                       # registered in lib.rs like the other modules
├── protocol/                    # pure: no tauri, no vault, no chat
│   ├── envelope.rs              # the fields, parse, serialise
│   ├── validity.rs              # the table, the receiver rules, reasons
│   ├── sequence.rs              # numbers, duplicates, gaps
│   ├── limits.rs                # the size constants (research R6)
│   ├── clock.rs                 # Clock
│   ├── seal.rs                  # Seal, PeerKey
│   └── relay.rs                 # Relay, Subscription
├── host/                        # pure
│   ├── store.rs                 # the SQLite file, one transaction per effect
│   ├── store_schema.rs          # the tables of data-model.md
│   ├── sessions.rs              # the session state machine, restart handling
│   ├── requests.rs              # questions and approvals, first answer wins
│   ├── commands.rs              # the command set, the checks, results
│   ├── handlers_read.rs         # list, resultHistory, history
│   ├── handlers_write.rs        # start, answer, instruction, interrupt, stop
│   ├── control_queue.rs         # per-session delivery to the agent, interrupt and stop first
│   ├── outputs.rs               # large outputs stored whole, fetched inline or as a file
│   ├── hxcf.rs                  # HXCF v1 writer (the chat's file format, own code)
│   ├── blobs.rs                 # the BlobStore seam, uploads and their deletion
│   ├── held.rs                  # refusals held in memory while the store cannot be written
│   ├── outbox.rs                # publish from the outbox, retry, back-off
│   ├── log.rs                   # the command log
│   ├── agent.rs                 # AgentLauncher, AgentSession, the line format
│   └── config.rs                # accepted controllers, project map, limits
├── controller/                  # pure
│   └── view.rs                  # per-session view: duplicates, gaps, catch-up
├── testing/                     # #[cfg(test)]
│   ├── fake_agent.rs  memory_relay.rs  manual_clock.rs  test_seal.rs  rng.rs  harness.rs  memory_blobs.rs
└── *_tests.rs                   # next to each module, plus commands_matrix, randomised, purity and the quickstart scenario
```

**Structure Decision**: One module in the existing crate, three pure subtrees and a test-only one (research R1). No new crate,
no workspace, no new dependency. The `agent-host/` folder under `<AppLocalData>` is a new device-local folder: when spec 112
lands it MUST be registered there as a protected kind (research R5).

## Order of work

The pull-request table of `tasks.md` is the order that counts; this list is the first sketch.

1. **Protocol**: envelope, validity, sequence, limits, with their tests; the manual clock and the test seal.
2. **Store and sessions**: the SQLite file, the transaction rules, the session and request state machines, restart handling.
3. **Commands and the outbox**: the command set, every refusal reason, the log, publish from the outbox.
4. **Test infrastructure and the controller**: the fake agent, the in-memory relay, the controller view, the harness; the
   command matrix and the randomised runs (SC-001 to SC-007).
5. **Spikes S1 to S5** in parallel from the start, each on its own branch; S6 is done. S1 may lower the constants of R6.
6. **ADR** for the transport and the trust model, and the corrections to the design document (done with the plan: the host
   binary and the reuse paragraph).

Open for step 3 or 4 of the design, not this spec: the production seal (gift wrap, then the ratchet), whose persistence has to
move behind a trait before a phone shows real agents (research R4, S6).

## Amendment 2026-12-22: answer at the machine, outdated instructions

Spec FR-012a and FR-012b, clarified 2026-12-23. No new table, no new dependency, no schema change beyond values: the
`input` event and `by: "machine"` live in the existing `events` and `requests` columns.

- **Lines.** `agent.rs` parses two more host lines, `answered` and `input` (contracts/seams.md). `AgentError` gains
  `AlreadyAnswered`.
- **Answer at the machine.** `requests.rs` takes an `answered` line: an open request is answered by the machine; a request answered by a controller whose `answer` is not delivered yet (waiting in `control_queue.rs`, or its call running) gets a second `answered` by the machine in one transaction, a waiting command is cancelled in it (log `cancelled`) and the request is not closed; anything else is a `raw` step. The worker of
  `control_queue.rs` treats `AlreadyAnswered` from `AgentControl::answer` as `cancelled` and keeps the session running.
- **Input events.** `handlers_write.rs` appends `input` (`instruction` with its text, `interrupt` without) in the
  transaction that accepts the command; the session driver appends `input` by the machine for an `input` line. The text is
  shortened as a step's (FR-017), with an output of kind `input` when it was cut.
- **Outdated.** `commands.rs` reads `basis` from an `instruction` (missing: `malformed`); `handlers_write.rs` refuses
  `rangeBeyondLatest` above the latest event and `outdated` when an `input` or `answered` event above `basis` names
  another `by` (`json_extract` on `events.body`, one query in the accepting transaction). `Reason` gains `Outdated`.
- **Controller.** `controller/view.rs` offers the `basis` of the last applied event and takes the last `answered` of a
  request.
- **Fake agent.** The script gains `answered_at_machine(request)` and `typed_at_machine(text)`, and the fake control can be
  told to answer `AlreadyAnswered`, so every rule is tested without a CLI.

Order: one pull request (H, tasks.md), tests first. It must land before the spec of step 2, whose adapters emit the two
lines.

## Complexity Tracking

No constitution violation to justify.
