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

**Decision**: Constants in one file, `protocol/limits.rs`: `MAX_EVENT_BYTES = 6 KiB` (the serialized envelope before
sealing), `MAX_RECOVERY_ITEM_BYTES = 5 KiB` (maximum event/result body and list entry, leaving room for recovery wrapping), `TITLE_MAX_BYTES` and `BRANCH_MAX_BYTES` 256 B and `REQUEST_PREVIEW_BYTES` 2 KiB (a request's prompt and options each), `CONTROL_QUEUE_LEN` 32 (commands of a session waiting for the agent),
`OUTPUT_INLINE_BYTES = 3 KiB` (the largest output a result carries whole; a larger one is fetched as a file, see R13), `OUTPUT_MAX_BYTES = 200 MiB` (the
largest stored output, the chat's `MAX_PLAINTEXT`), `MAX_SEALED_BYTES = 32 KiB` (the smallest gift wrap a measured relay
accepts, S1; below the chat's `MAX_WRAP_BYTES` of 60 KiB, `chat/peer/wrap.rs:20`). A step event carries at most 2 KiB of
text of a result; the rest is fetched as output. Nothing else in the code names the numbers.

**Rationale**: S1 measured one of the default relays refusing every gift wrap over 32,768 bytes, and a 16 KiB envelope
wraps to 38,765 bytes. A 12 KiB gift-wrap input wraps to 27,841 bytes. Since the envelope is embedded as JSON text in
the rumor, its serialized form can double when it contains backslashes; a 6 KiB serialized envelope therefore stays
within that measured 12 KiB input even in the worst case. The 5 KiB recovery item and 3 KiB inline output satisfy the
same compile-time ordering checks (two 2 KiB previews in one body, an inline output in base64 in one body). The planned
ratchet (R4) adds another base64 layer; with it the envelope has to come down to about 4 KiB, which must be checked
again when the ratchet is built.

**Before S1** (2026-12-05): 16 KiB, 12 KiB, 8 KiB and 60 KiB, taken from the chat's wrap limit.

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
controller). A controller that resends a command and is answered `replay` recovers the original's outcome with `resultHistory`: the
host keeps the nonce of every command it answered, accepted or refused, also by the validity check, so a command refused for now
(`limitReached`, `clockSkew`) cannot run when the relay delivers it again (contracts/protocol.md, "Nonces").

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
effect on later steps (FR-022). S6 was done with the plan; S1 to S5 on 2026-12-10.

| Spike                | Verdict                            | In short                                                                                                        |
| -------------------- | ---------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| S1 Relays            | the design changes (numbers)       | about 125 ms a round trip; one relay takes no gift wrap over 32 KiB, so the sizes of R6 came down               |
| S2 Claude Code hooks | the design stands, with conditions | a hook waits at least an hour with `timeout` set; a hook that runs out denies nothing                           |
| S3 Background resume | the design changes slightly        | an open session is copied, only a closed one is taken over                                                      |
| S4 Codex attach      | the design changes                 | VS Code's Codex sessions can only be watched; the host's own app-server sessions are led                        |
| S5 Doze on Android   | nothing in this spec               | without a foreground service no connection seconds after leaving the screen; with one, held through Doze on USB |
| S6 Chat transport    | the design changes slightly        | wrap and seal reusable; ratchet, verification and delivery are not                                              |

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

### S1. Relays — done 2026-12-10

**Question.** On the operator's relays: round-trip time in normal use, the largest event accepted, the rate before throttling,
whether an expiration mark is honoured, whether non-stored events pass.

**Method.** A throwaway probe over `nostr-sdk` 0.45 on `spike/114-1` (`ffb5edb6c`, `296650aef`) that publishes events of
kind 1059 of growing size and rate to the relays named in the environment (`AH_SPIKE_RELAYS`, the app's three default Nostr
relays, `sync/servers.rs`) and reads them back with a second client; times from the probe's own clock, on the operator's
home line. Whether an event is stored is asked over a fresh connection, so no client cache answers. A second mode builds
gift wraps the way `sync/gift_wrap.rs` does and prints their size. Two runs: 05:17 and 05:25 UTC. Addresses are not
recorded; relays are numbered in the order of the list.

**Setup.** All three run strfry, read from NIP-11: relay 1 1.1.0-158 (NIPs 11, 40, 59, 70; `max_message_length` 1,000,000),
relay 2 1.1.3-3 (11, 40, 70; 131,072), relay 3 1.1.3 (11, 40, 70; 1,000,000).

**Result.**

| Measured                      | Relay 1                                                  | Relay 2                                                        | Relay 3                                                |
| ----------------------------- | -------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------ |
| Round trip, 4 KiB event, n=20 | no event delivered live within 10 s, though all accepted | median 125–134 ms, p95 202 ms                                  | median 121 ms, p95 132–201 ms                          |
| Largest event of kind 1059    | not measured: banned after 20 events and one of 16 KiB   | 61,857 B accepted, 65,953 B refused ("event too large")        | 16,801 B accepted; "gift wrap larger than 32768 bytes" |
| Rate, 1 KiB events for 5 s    | "rate-limited: you are noting too much", then banned     | 20/s all taken; 50/s one in five timed out; 100/s rate-limited | 100/s all taken                                        |
| Expiration (NIP-40)           | —                                                        | an expired event refused; one expiring in 5 s gone after 10 s  | the same                                               |
| Ephemeral kind 21059          | —                                                        | accepted (second run: refused while rate-limited)              | delivered live in 19–29 ms; still readable right after |

Gift-wrap sizes (rumor, seal and wrap as `sync/gift_wrap.rs` builds them, with an expiration tag): a plaintext of 4,084 B
wraps to 11,457 B, 8,180 B to 19,649 B, 10,228 to 14,068 B to 27,841 B, 14,196 B to 33,305 B, 16,372 B to 38,765 B,
20,468 to 24,564 B to 55,149 B. NIP-44's padding makes the size jump in steps.

[Guessing] Relay 1 hands kind 1059 only to a subscriber that authenticated as the tagged key (NIP-42), which the probe did
not do; it accepted the events. [Likely] strfry keeps ephemeral events for a few minutes (its default), so "readable right
after" is not a store.

**Verdict.** The design changes in its numbers. The relays are fast enough for one event per step (about 125 ms), honour
NIP-40, and pass ephemeral events, so a later live-text step is possible. But one default relay refuses any gift wrap over
32 KiB, below the chat's 60 KiB, and relays throttle at very different rates.

**Effect on later steps.** R6: `MAX_SEALED_BYTES` 32 KiB, `MAX_EVENT_BYTES` 6 KiB, `MAX_RECOVERY_ITEM_BYTES` 5 KiB,
`OUTPUT_INLINE_BYTES` 3 KiB (T059); the size tests pass with them. The `Relay` trait of R3 fits: the later adapter sends to
every relay of the list and reports `Offline` only when none accepted; it paces its own publishing (well under 20 events a
second per relay) so a burst of steps does not get the host banned; and it subscribes with authentication where a relay
asks for it. Outside this spec: the chat's own wraps of up to 60 KiB were refused by relay 3 above about 10 KiB of ratchet
plaintext; the chat's limits became 32 KiB and 10 KiB on 2026-12-22 (spec 095 research R5).

### S2. Claude Code hooks — done 2026-12-10

**Question.** The time limit of a permission hook and what the agent does after it; whether a stop hook can deliver a new
instruction; whether the hook payload carries the session id.

**Method.** A `PermissionRequest` hook that logs its payload, waits a set time and then allows, and a `Stop` hook that blocks
once with a new instruction, in a scratch git folder with Haiku and `--setting-sources project,local`. Two entry points: the
installed CLI started by hand in a pseudo-terminal (`script`), and the VS Code extension's own binary started the way the
extension starts it (`CLAUDE_CODE_ENTRYPOINT=claude-vscode`, `stream-json`, `--permission-prompt-tool=stdio`), driven by a
script that plays the UI and either answers its permission request or leaves it open. Code: `spike/114-2` at `d469b7bff`.

**Setup and versions.** CLI 2.1.305; the extension `anthropic.claude-code` 2.1.337 in VSCodium (its binary 2.1.337, Agent SDK
0.3.337); Linux x86_64.

**Result.**

| Case                                                                    | CLI (terminal)                                                                                  | VS Code binary                                                                                            |
| ----------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| Hook waits 20 s, then allows (no `timeout` set)                         | Allowed after 20 s; while it waits the screen shows the running hook and no permission dialog   | Allowed after 20 s; the UI's open permission request is withdrawn (`control_cancel_request`)              |
| Hook waits 70 s, no `timeout` set                                       | —                                                                                               | Allowed after 70 s                                                                                        |
| Hook waits 620 s, no `timeout` set                                      | —                                                                                               | The hook is ended before it answers; the session waits for the UI                                         |
| Hook waits 660 s with `"timeout": 1200`                                 | —                                                                                               | Allowed after 660 s                                                                                       |
| Hook waits 3700 s with `"timeout": 7200`                                | —                                                                                               | Allowed after 3700 s                                                                                      |
| Hook waits 15 s with `"timeout": 5`                                     | The hook is ended at 5 s; the normal permission dialog appears and waits; nothing is denied     | The hook is ended at 5 s; the UI's permission request stays open and the session waits; nothing is denied |
| UI answers at once while the hook waits                                 | —                                                                                               | The UI's answer counts at once; hook and UI request run side by side, the first answer wins               |
| `Stop` hook returns `{"decision":"block","reason":"<new instruction>"}` | The agent carries out the reason as a new instruction; the screen shows it as "Stop hook error" | The same                                                                                                  |

The payload of both hooks carries `session_id`, `transcript_path`, `cwd`, `permission_mode` and `prompt_id`; the permission
hook adds `tool_name`, `tool_input` and `permission_suggestions`; the stop hook adds `last_assistant_message` and
`stop_hook_active`, which is true on the stop after a blocked one, so the hook cannot loop.

**Verdict.** The design stands, with two conditions. A hook can hold a permission request for a person on the phone for at
least an hour when its `timeout` is set; without it the default ends between 70 s and 620 s. A hook that runs out of time
denies nothing: the request falls back to the person at the machine. In a terminal the local dialog is hidden while the hook
waits; in VS Code both run side by side and the first answer wins.

**Effect on later steps.** Step 5 (level 2): the host's hook sets an explicit `timeout` as long as the answer window it
promises, and, for terminal sessions, ends early with no decision when no controller is connected, so the person at the
machine is not locked out. A stop hook can deliver an instruction from the phone; the host's local hook channel is keyed by
`session_id`.

### S3. Background resume of a session started by hand — done 2026-12-10

**Question.** Does `--bg --resume <id>` continue the session under the same id, or start a copy, when the original is open in
VS Code or a terminal; what does the session listing show for it.

**Method.** In trusted scratch git folders with Haiku: a closed session made with `claude -p`; a session left open in a
terminal (pseudo-terminal, `--session-id` given); a session left open in the VS Code extension's binary (`stream-json` on a
held pipe). Each was told a word to remember, then resumed with `claude --bg --resume <id>` and asked to write the word into a
file; `claude agents --json` (and `--all`) read before and after. Code: `spike/114-3` at `969b848c6`.

**Setup and versions.** CLI 2.1.305 for `--bg`, `agents`, `logs` and `stop`; the VS Code binary 2.1.337 for the open VS Code
session.

**Result.** A closed session continues in the background under the same id with its whole conversation (it wrote the word).
A session open in a terminal or in VS Code is not taken over: `--bg` starts a copy with a new id and says so on its output
("session … is open in another Claude Code process, so this started a copy as …. The original conversation is unchanged.");
the copy carries the conversation, the original stays open and unchanged. `claude agents --json` lists every running session
of the user: open sessions of the terminal and of VS Code alike as `kind: interactive` with `sessionId`, `cwd`, `pid`, a
`name` and `status` (`idle`, `busy`, `waiting`), background ones as `kind: background` with a short `id` and `state`
(`blocked`, `done`); `--all` adds finished background sessions. The copy names its original nowhere, neither in the listing
nor in a field of its transcript; only the `--bg` output does. Two more findings: a background session refuses to edit the
shared checkout and asks for a git worktree unless the project sets `"worktree": {"bgIsolation": "none"}`; and a background
session that needs a permission stays `blocked` until someone attaches (`claude attach`) or a hook answers.

**Verdict.** The design changes slightly. Level 1 can take over a session started by hand only once it is closed; while it
is open, taking over means a copy (FR-011), and the host learns the link only from the `--bg` output.

**Effect on later steps.** The Claude adapter reads the copy note from the `--bg` output to set `parent_id`; it decides
between the same id and a copy from `claude agents --json` before it resumes. It starts background sessions with the
worktree isolation in mind (accept the worktree, or the project's `bgIsolation` setting). Permissions of a background session
need the hook channel of S2, because no one is attached.

### S4. Attaching to Codex — done 2026-12-10

**Question.** Can a second client, and the VS Code extension, attach to the same `codex app-server`.

**Method.** `codex app-server --listen ws://127.0.0.1:<port>` and `--listen unix://<path>` in a scratch git folder; the TUI
attached with `codex --remote`; a second client (a small Node script over the app-server protocol: `initialize`,
`thread/list`, `thread/resume`, `turn/start`) on the same server, and a third. The extension's launch was read from its
running processes and its settings and bundle. Code: `spike/114-4` at `d5ad035e6`.

**Setup and versions.** CLI 0.147.0; the extension `openai.chatgpt` 26.1117.41037 in VSCodium with its own bundled codex
0.171.0-alpha.13. The model's replies were not observed: the account's usage limit was reached during the test, so every turn
failed right after it started; the events of starting a turn were seen.

**Result.** One app-server takes several clients on `ws://` and on `unix://`. The TUI attaches with `--remote` to both. A
second client resumes the TUI's thread and sees its state; a turn it starts appears live in the TUI, and a client sees the
turns another client starts live (`turn/started`, `item/started`, `item/completed`, `turn/completed`). The VS Code extension
does not attach to a running app-server: it always starts its own `codex app-server` on stdio, and has no setting for another
one apart from the development-only `chatgpt.cliExecutable`. Its threads are stored on disk and appear in `thread/list` of any
other app-server, but not live. `codex app-server proxy --sock <path>`, which would bridge stdio to a socket, gave no answer in
the test. Not tried: resuming from another server a thread that is open in the extension, to leave a real thread untouched.

**Verdict.** The design changes. Codex sessions the host starts on its own app-server can be led (level 1), and the TUI can
attach to them; sessions started in VS Code can only be watched from their stored threads (level 2, no live events, no
answers).

**Effect on later steps.** The Codex adapter starts and owns one app-server on loopback or a unix socket and creates its
sessions there; the person attaches with `codex --remote`. Watching VS Code sessions reads their stored threads. Whether the
extension can be pointed at the host's server is left until it offers a setting for it.

### S5. Relay connection in Doze on Android — done 2026-12-10 (measurement only)

**Question.** What happens to an open relay connection when the phone goes to sleep, with and without a foreground service,
and how long until events are fetched on wake.

**Method.** A throwaway Android app on `spike/114-5` (`d26754f75`, `b941f9253`; OkHttp 4.12 websocket, AGP 9.3.1) that holds
one subscription for kind 1059 to relay 2 of S1 and logs to its own file: connection state, screen, power and Doze
broadcasts, and for every event its number and delay (`now` on the phone minus the send time in the event). The laptop
publishes one event a minute for 60 minutes with the S1 probe. Two runs of an hour each, screen off from the start: with a
foreground service of type `dataSync` ("fgs"), and with the activity sent to the background only ("plain"). The phone's
clock was ahead of the laptop's by 1,234 to 1,292 ms (measured over adb before and after each run, round trip about 80 ms);
the delays below have it taken off.

**Setup.** Pixel 11, Android SDK 37, on the operator's home Wi-Fi. The phone stayed on USB, so Doze was brought about as
Android's documentation does it for tests: `dumpsys battery unplug`, screen off, natural Doze for 10 minutes, then
`dumpsys deviceidle force-idle deep` for the rest. The phone went into Quick Doze on its own and was in deep `IDLE` from
the second minute of the fgs run and from the 34th of the plain run.

**Result.**

| Run   | Events received | Delay                           | Connection                                                                                                                        |
| ----- | --------------- | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| fgs   | 60 of 60        | median about 220 ms, max 330 ms | one connection for the whole hour, no reconnect, through deep Doze                                                                |
| plain | 1 of 60         | (the one: 1.6 s, from storage)  | broken 5 s after the app left the foreground, before the screen went off; every reconnect for the hour failed with "unknown host" |

In the plain run the app kept running and retried every 5 seconds through all of Doze, light maintenance windows included,
and never reached the network; one pause of 10 minutes. The network block came with leaving the foreground, not with Doze.

Not measured: the phone off USB. On USB the processor does not suspend (the plain app's timer ran throughout), so whether
the foreground service's connection survives a real sleep, and how incoming data wakes it, is still open. The run can be
repeated unplugged with adb over Wi-Fi.

**Verdict.** Nothing in this spec. Without a foreground service the app has no relay connection seconds after it leaves the
screen, so the chat's route alone (version 1 of the design, section 7) shows agent events only when the app is opened, and
then from a catch-up. A foreground service held the connection through simulated deep Doze with no extra delay.

**Effect on later steps.** For the separate spec on background work and waking (not written yet; the design document,
section 7, points here): the "agent watch" foreground service is worth building, after an unplugged run confirms it; a
catch-up on opening must subscribe from the last event seen, not from now.
