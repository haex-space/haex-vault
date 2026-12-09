# Research: Remote agent host core

Decisions of the plan, with what they rest on, and the notes of the spikes. Checked against the code on 2026-12-05. A claim
marked _not verified_ was not tested.

## R1. Where the code lives

**Decision**: A module `src-tauri/src/agent_host/` in the existing app crate (`haex_lib`), split into `protocol/`, `host/`,
`controller/` and a test-only `testing/`. The first three MUST NOT use `tauri::`, the vault database types or anything of
`crate::chat`, `crate::sync` or `crate::state`; a test scans their sources and fails on such an import (`purity_tests.rs`).

**Rationale**: The repository is one crate with no workspace (`src-tauri/Cargo.toml`, `[lib] name = "haex_lib"`), and every
feature is a module with its `*_tests.rs` files next to it. A new crate would need a workspace first, which is a structural
change for a feature that has no second consumer yet. Step 6 does have one: a host on a machine without a vault. The `haex`
binary is the whole Tauri app, which on Linux links GTK and WebKit (the devShell note in the constitution: plain `cargo`
fails in those sys crates), so step 6 will want a small headless binary. The purity rule keeps that move mechanical: lifting three
directories into a crate later, instead of untangling them.

**Alternatives**: A separate crate now (premature, needs a workspace); the module without a purity rule (the move in step 6
becomes a refactor); `haex --agent-host` on the app binary (see above; the design document said so and is corrected).

## R2. Time

**Decision**: `type Clock = Arc<dyn Fn() -> i64 + Send + Sync>`, milliseconds since the Unix epoch, the same shape as
`chat::peer::delivery::Clock`. `testing::ManualClock` can be moved forward **and back**. Every function that decides on
validity takes `now` from it. Timers that only delay (the relay's simulated latency, retry back-off) use tokio's paused time
(`#[tokio::test(start_paused = true)]`, already used in `vault_events_tests.rs` and `prompt_park_tests.rs`).

**Rationale**: Issued-at and expiry are wall-clock times compared across two devices; tokio's paused time moves
`tokio::time::Instant` and not the system time, so it cannot express them. The chat's `TestClock` (`chat/peer/test_support.rs`)
adds an offset to the real time and "never into the past", because the in-process relay it uses refuses events whose
expiration has passed in real time; ours is an in-memory relay with no such rule, and the edge case "the host's clock jumps
backwards" needs the other direction.

**Alternatives**: `SystemTime` called directly (untestable, SC-004 cannot hit its boundaries); reusing the chat's `TestClock`
(forward only, and it would couple `agent_host` to `chat`, against R1).

## R3. The relay seam and the in-memory relay

**Decision**: A trait `Relay` with `publish(to, sealed)` and `subscribe(me, since)` and nothing else (contract:
[seams.md](contracts/seams.md)). `testing::InMemoryRelay` implements it, with faults set per test: delay, drop, duplicate,
reorder, offline windows, a retention time after which it forgets, and no enforcement of message expiry (FR-020). The
production adapter over `nostr-sdk` is **not** part of this spec.

**Rationale**: The chat has no such seam: `Delivery` holds a concrete `nostr_sdk::client::Client` and calls `send_event`,
`notifications()` and `subscribe` on it (`chat/peer/delivery.rs`, `delivery_send.rs`). Its tests start a real local relay on a
port (`test_support.rs`, `mock_relay`), which runs in real time, cannot drop or reorder on demand and so cannot give SC-001's
1,000 randomised runs in under a minute. The smallest surface that serves the host is publish and subscribe-since: the
controller's catch-up is "everything since T", and everything else (gaps, ranges) is the host's own protocol.

**Alternatives**: Wrapping `nostr_sdk::Client` from the start (drags the vault-coupled `Delivery` shape in; the adapter comes
with the step that pairs a host and needs a key to talk to); `LocalRelay` for the randomised tests (slow, not deterministic).
`LocalRelay` stays the right tool for the later adapter's integration test.

## R4. Sealing (decision left to the plan by the spec; the reuse assessment is S6)

**Decision**: A trait `Seal` (`seal(to, plaintext, now)` and `open(sealed)` giving the sender key and the plaintext). This spec
ships `testing::TestSeal`: it hides the plaintext from the relay, names the sender, and fails on a changed byte. It ships no
production seal. The production seal is, in this order: (1) `sync::gift_wrap::{wrap_shaped_at, unwrap_shaped}` with the shape
of `chat/peer/wrap.rs`, lifted to be usable without `sync::presence` (a small extraction, no behaviour change); (2) the Olm
ratchet of ADR 0026, which needs its persistence behind a store trait and is its own change to security-sensitive chat code.
The envelope rules (FR-001 to FR-005) do not depend on either.

**Rationale**: S6 shows the wrap and seal layers carry over almost as they are, the ratchet does not (it takes
`CrdtTransaction` and `Query` everywhere and keeps its pickles in vault tables). Forward secrecy matters here, because the
relay holds sealed events for up to 30 days and they carry code and tool output; a seal to the static key alone would let a
later key theft read that history. That is a reason to do (2) **before** a phone shows real agents (step 4), not a reason to
do it inside this spec: nothing is exposed while no production transport exists. The open item is recorded in
[plan.md](plan.md) and in the design document.

**Alternatives**: Doing the ratchet extraction first (moves a security-reviewed module for a feature that cannot use it yet);
a new seal written for the host (a second implementation of what `gift_wrap.rs` already does).

## R5. The transcript store

**Decision**: One SQLite file per **device** (the host belongs to the machine, not to a vault), opened through
`haex_crdt::rusqlite`, which the app already re-exports with SQLCipher bundled; a file opened without a key is a plain
SQLite file, so no new crate is needed. Location: `<AppLocalData>/agent-host/host.db`, where the repository keeps data of the
device and not of a vault (CONTEXT.md, "Vault folder"). WAL mode; every event is appended in one transaction that also takes
the next sequence number. Tables in [data-model.md](data-model.md).

**Rationale**: The things that must be atomic together are host-owned state: a sequence number with its event or result and
outbox row, a sender-scoped nonce with command acceptance, or a request transition with its event. SQLite transactions give
that; append-only files would need their own recovery. Agent I/O happens after the acceptance transaction and cannot be part
of it. If a host restart makes the outcome of an in-flight agent action unknown, the host ends that session with an error
and does not replay the accepted command; the controller can then decide what to do. The vault database is wrong because the
spec says transcripts are not vault data, and a host without a vault has none.

**Cross-feature note**: Spec 112 (device-local data) will require every folder of the device to be a registered kind. When it
lands, `agent-host/` MUST be registered as **protected**: deleting the file forgets the nonces, which would let a command that
is still valid be replayed.

**Alternatives**: JSON lines per session (no atomic number-and-event, no indexed range reads); the vault database (see above).

## R6. Sizes

**Decision**: Constants in one file, `protocol/limits.rs`: `MAX_EVENT_BYTES = 16 KiB` (the serialized envelope before
sealing), `MAX_RECOVERY_ITEM_BYTES = 12 KiB` (maximum event/result body and list entry, leaving room for recovery wrapping), `TITLE_MAX_BYTES` and `BRANCH_MAX_BYTES` 256 B and `REQUEST_PREVIEW_BYTES` 4 KiB (a request's prompt and options each), `CONTROL_QUEUE_LEN` 32 (commands of a session waiting for the agent),
`OUTPUT_INLINE_BYTES = 8 KiB` (the largest output a result carries whole; a larger one is fetched as a file, see R13), `OUTPUT_MAX_BYTES = 200 MiB` (the
largest stored output, the chat's `MAX_PLAINTEXT`), `MAX_SEALED_BYTES = 60 KiB` (the chat's `MAX_WRAP_BYTES`, `chat/peer/wrap.rs:20`, which
the host's own seal must also respect). A step event carries at most 2 KiB of text of a result; the rest is fetched as
output. S1 may lower the numbers; nothing else in the code names them.

**Rationale**: 60 KiB is a hard bound that the repository already enforces on a wrap. The relays' own limits are lower or
higher than that; _not verified_ until S1. A conservative default with one place to change it is cheaper than a guess spread
over the code.

## R7. Replay and ordering

**Decision**: Sequence and replay rules are scoped to their streams. **Events** (host to controller) carry a gap-free
sequence number per session, shared across controllers; a controller drops duplicates, asks for missing ranges, and compares
its latest applied sequence with `list` on (re)connect, every 30 seconds while connected and after each detected gap, so a dropped final event is discovered. Recovery item sizes and serialized
recovery envelopes are capped to leave room for their wrappers.
**Commands** (controller to host) have a sequence per sender and session, but are deduplicated by the sender-scoped
**nonce**: the host records `(sender, nonce)` with the command's effect in one transaction and keeps it until `expiresAt` plus
the skew tolerance has passed, using a persistent monotonic clock high-water mark, raised at every incoming command and by a 60-second tick, so a wall-clock rollback cannot revive a
pruned nonce. A controller's command sequence may have gaps, because a command can expire before it is sent. **Results** use a
host-to-controller control sequence per recipient; result bodies remain persisted after relay acceptance and `resultHistory`
returns bounded pages to repair control gaps. A `history` result is a fresh control-stream envelope containing the original
event sequence numbers; the host never republishes an expired event envelope as current.
Each controller is sent the same session events with the same numbers (the outbox holds one sealed copy per accepted
controller). A controller that resends a command and is answered `replay` knows the original was accepted: the host keeps
only nonces of accepted commands.

**Rationale**: This reads FR-005 for the direction in which a gap is normal. A start command has no session yet, so it and
`list` travel on a **control stream** (session id `null`, own sequence numbers), and the host's answers to them are `result`
messages on the same stream. Only transcript events of a session are stored in its event sequence.

**Receiver rule that the spec implies and the contract states**: besides "not expired", the receiver refuses a message whose
own validity (`expiresAt - issuedAt`) is longer than the maximum for its type, so a controller cannot grant itself a start
command valid for a year. Reasons added to FR-007: `clockSkew` (issued-at ahead of the host's clock by more than the
tolerance) and `validityTooLong`.

## R8. The fake agent and the line format

**Decision**: The host talks to an agent through `AgentDriver` (lines in, answers and control out) and `AgentLauncher`
(contract: [seams.md](contracts/seams.md)). The lines are a **neutral JSON line format owned by the host**
(`text`, `toolCall`, `toolResult`, `question`, `finish`, `copy`); a line that does not parse is recorded as `raw` and the session
goes on. `testing::FakeAgent` runs a script in-process and can also crash, produce a 10 MB result, print a malformed line and
announce a copy of itself. The adapters of step 2 translate each vendor's own stream into this format.

**Rationale**: Step 1 must not freeze a vendor's shape: the hook and stream details of both CLIs are open (S2 to S4). A
neutral format is what the host's rules (FR-011 to FR-014) are written against. The fake is in-process because the tests need
to hold it at a point ("a question is open") and move the clock, which a child process makes hard.

**Alternatives**: The fake prints Claude's `stream-json` (freezes a vendor, pulls step 2's parser into step 1); a child
process for the fake (slow, no control over timing).

## R9. Project identity on the wire

**Decision**: The `project` of a start command is a **device-independent identity**, never a path: `git:<normalised remote
URL>` or `id:<opaque>` for a folder without a remote. The host resolves it to a folder through its own configuration; the
folder never leaves the machine. In this spec the identity is an opaque string and the configuration a map given to the host.
The normalisation of remote URLs is decided with the allowlist (step 3).

**Rationale**: Principle III of the project constitution (`.specify/memory/constitution.md`): a project's identity is its git
remote or an opaque id, and paths are resolved locally and never cross a device boundary. The controller shows projects of
several machines side by side, so it needs the same name for the same project on each.

## R10. Sending never blocks local work

**Decision**: Every event is stored first, then queued in an outbox and published by a separate task that retries with
back-off; the agent and the store never wait for the relay. A test runs a whole session with the relay offline from the start
and checks that the transcript is complete and the controller catches up when the relay returns.

**Rationale**: Principle VII of the constitution: relay unavailability MUST NOT prevent local work. It is also what makes the
catch-up of SC-002 true: the host's store, not the relay, is the record.

## R11. Tests

**Decision**: `*_tests.rs` files next to the modules, included with `#[path]` as `chat/peer/mod.rs` does. One shared harness
(`testing/harness.rs`): a host, a controller, an in-memory relay, a manual clock, a fake agent. Randomised runs use a small
seeded generator in `testing/rng.rs` (no new crate); a failing run prints its seed and `AGENT_HOST_SEED=<n>` repeats it.
`testing` is `#[cfg(test)]`; later steps in the same crate use it directly. The 30-case command matrix of SC-003 is a table in
`commands_matrix_tests.rs`, one row per validity row and refusal reason.

**Rationale**: It is the layout the chat's tests use and the repository's rule for Rust tests. A seed makes SC-001's randomised
runs reproducible.

## R12. Where the spikes run

**Decision**: Spike code is throwaway and lives on a branch `spike/114-<n>` named in the note by commit; it is not merged.
Notes go into this file under S1 to S6. A note records tool versions and setup but never an address, key, token or log with
secrets (constitution I); the operator's relay addresses are read from the environment when a probe runs and are not written
down.

---

## R13. Large outputs as files

**Decision**: An output over `OUTPUT_INLINE_BYTES` is fetched whole as an encrypted file, as the chat sends too-long text
(spec 072): the host core encrypts it in the chat's HXCF v1 format (its own writer in `host/`, so the pure subtree imports
nothing of `chat`; the tests, exempt from the purity rule, decrypt it with the chat's reader and compare the writer's bytes
with the chat's `Encryptor` for the same key and prefix), uploads it through the `BlobStore` seam only
when it is first fetched, reuses the reference for 24 hours and then deletes the file. The result of such an `output`
follows when the upload ends (contracts/protocol.md, "Outputs"). It carries the plaintext `sha256` next to the file
reference, because the chat's reader checks the plaintext against it. An output is stored up to 200 MiB, the chat's file
limit (`OUTPUT_MAX_BYTES`).

**Rationale**: One command instead of 1,280 `output` commands for 10 MB at 8 KiB each, each with its own envelope, nonce,
result and relay round trip. Uploading only on demand keeps code off a third-party server unless someone asked for it; the
24-hour deletion and the key that travels only inside the sealed result keep its exposure short and unreadable to the
server. Storing the key before the upload lets an interrupted upload be redone into the same file, so no file is left that
the host cannot delete.

**Alternatives**: Chunks over the relay (the previous design: many round trips and a result per chunk); uploading every
large output when it is written (puts code on a server nobody asked for); relying on the server to expire files (Blossom
has no lifetime for a blob; the `expiration` tag bounds only the authorisation).

**Cost**: A whole request over `OUTPUT_INLINE_BYTES` now depends on the blob server before it can be answered; with chunks
it depended only on the relay. Accepted: such requests are rare, and the person still sees the preview.

## Spike notes

Each note has: question, method, setup and versions, result, verdict (the design stands / the design changes / blocked), and
effect on later steps (FR-022). S6 was done with the plan; S1 to S5 need the operator's own setup and are open.

### S6. How much of the chat transport a host without a vault can use — done 2026-12-05

**Question.** For each piece of the vault-to-vault chat, can a participant without a vault database and without a vault
identity use it as it is?

**Method.** Reading `src-tauri/src/chat/peer/` and `src-tauri/src/sync/gift_wrap.rs` for what each piece needs from the vault,
by a read-only pass; the three claims that decide the plan (no relay seam, the clock type, the wrap size limit) were then
checked by hand. Not run, not tested. Crate versions from `src-tauri/Cargo.toml`: `nostr` 0.45 (nip44, nip59), `nostr-sdk`
0.45, `vodozemac` =0.11.2.

**Result.**

| Piece                                                                                   | Needs the vault?                                                                                                                           | Verdict                                                                                                                 |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| `sync/gift_wrap.rs`, `chat/peer/wrap.rs` (rumor, seal, wrap; take `now` and raw keys)   | No database; imports `sync::presence` for an error type and a key helper                                                                   | As it is, after a small extraction                                                                                      |
| `chat/peer/envelope.rs`                                                                 | Carries `from` (vault), `card`, vault ids, the gate answer                                                                                 | Needs change: a host has no vault id or card                                                                            |
| `chat/peer/verify.rs`                                                                   | Fully: takes `CrdtTransaction`, verifies the card's vault signature, requires the sealing device on that card, reads blocks and contacts   | Missing: a host needs "the sealing key is a paired controller". Only the drop codes and the decode step carry over      |
| `ratchet/` (account, session, store, record, reset)                                     | The Olm logic is pure, but every function takes `CrdtTransaction` or `Query`; pickles live in vault tables (migration `0063_chat_ratchet`) | Needs change: persistence behind a store trait; account, session and pickle handling can be lifted                      |
| `ratchet/wire.rs`                                                                       | Imports `verify::Drop`                                                                                                                     | Nearly as it is                                                                                                         |
| `outbox*`, `delivery*.rs`                                                               | `VaultDb`, `Me` and the card-derived targets throughout; a concrete `nostr_sdk::Client`                                                    | Needs change or rewrite; the idea (store the sealed wrap, republish the same one) and the back-off constants carry over |
| `store.rs`, `messages.rs`, `session.rs` (`PeerRegistry`, `Me`), `gate.rs`, `targets.rs` | Vault database, cards, contacts                                                                                                            | Not applicable; the host needs its own store and a paired-peer list                                                     |

Other answers: there is **no relay seam** (concrete `Client`); the chat's time is `Clock = Arc<dyn Fn() -> i64 + Send + Sync>`
for `Delivery` only, `TestClock` moves forward only, and `tokio::time` is used directly in the delivery loop; the crates
(`nostr`, `nostr-sdk`, `vodozemac`, `secp256k1`, `hkdf`, `zeroize`) carry no Tauri types, the coupling is in the repository's
own code; the tests use a real in-process relay (`LocalRelay` on a local port) and scenario files, with no in-memory relay.

**Verdict.** The design changes slightly. The wrap and seal layers are reusable; the ratchet, the verification and the delivery
orchestration are not, and forward secrecy is therefore not free as the design document's section 2 implied. The decision of R4
follows from this.

**Effect on later steps.** Step 3 or 4 needs the extraction of the ratchet's persistence (an own change) before a phone shows
real agents. A host-specific verification (paired controller keys, the signed device list) is new code in step 3. The design
document was corrected for the reuse paragraph and the host binary (R1).

### S1. Relays — open

**Question.** On the operator's relays: round-trip time in normal use, the largest event accepted, the rate before throttling,
whether an expiration mark is honoured, whether non-stored events pass.

**Method.** A throwaway probe over `nostr-sdk` that publishes sealed events of growing size and rate to the relays named in
the environment and reads them back with a second client; times from the probe's own clock. Setup recorded: the relay
software and version where it can be told, never the address.

**Decides.** R6 (the constants), the fit of the `Relay` trait of R3, and whether the optional live-text step is possible.

### S2. Claude Code hooks — open

**Question.** The time limit of a permission hook and what the agent does after it; whether a stop hook can deliver a new
instruction; whether the hook payload carries the session id.

**Method.** Installed version 2.1.305 at the time of writing. A hook script that waits a set time before answering, in a
session started by hand and one in VS Code; observe the agent. Then a stop hook that returns an instruction.

**Decides.** Whether step 5 (level 2, sessions attached by hand) can promise answers from the phone, and the shape of the host's
local hook channel.

### S3. Background resume of a session started by hand — open

**Question.** Does `--bg --resume <id>` continue the session under the same id, or start a copy, when the original is open in
VS Code or a terminal; what does the session listing show for it.

**Method.** The help text says both are possible ("continues that session in the background under the same ID, or starts a
copy and says so"); the behaviour is not yet seen. Try it with an open and a closed session and read `claude agents --json`.

**Decides.** Whether a session started by hand can be taken over (level 1) and how the copy link of FR-011 is used.

### S4. Attaching to Codex — open

**Question.** Can a second client, and the VS Code extension, attach to the same `codex app-server`.

**Method.** Installed 0.147.0. Start the app server with a listen address, attach the TUI with `--remote`, then a second
client; check what the VS Code extension does when pointed at it (_not verified_ that it can be).

**Decides.** Whether Codex sessions started in VS Code can be led (level 1) or only watched (level 2), and the Codex adapter.

### S5. Relay connection in Doze on Android — open (measurement only)

**Question.** What happens to an open relay connection when the phone goes to sleep, with and without a foreground service,
and how long until events are fetched on wake.

**Method.** A throwaway build on the operator's phone that holds a subscription and logs connection state and the time a
published event takes to arrive, screen off for 10 minutes and for an hour.

**Decides.** Nothing in this spec. The result goes to the separate spec for background work and waking, shared with file sync.
