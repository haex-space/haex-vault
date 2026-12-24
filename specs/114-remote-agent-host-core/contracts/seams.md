# Contract: the seams of the host core

The five places where the host core meets something that is replaced in tests and, in later steps, in production. Written as
Rust signatures for precision; the final shape (boxed futures or an attribute for object safety) is the implementation's
business. All five live in `agent_host::protocol` or `agent_host::host` and use no Tauri or vault type (research R1).

## Clock

```rust
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>; // ms since the Unix epoch
```

Test: `testing::ManualClock` with `advance(ms)` and `set(ms)`, in both directions. Production: the system time.

## Seal

```rust
pub struct PeerKey(pub [u8; 32]);          // a device public key

pub trait Seal: Send + Sync {
    fn seal(&self, to: &PeerKey, plaintext: &[u8], now_ms: i64) -> Result<Vec<u8>, SealError>;
    fn open(&self, sealed: &[u8]) -> Result<Opened, SealError>;   // Opened { from: PeerKey, plaintext }
}
```

`open` fails on a changed byte and on a message not sealed to this party. The relay sees only the sealed bytes. Test:
`testing::TestSeal`. Production, in order (research R4): a gift-wrap seal built from `sync::gift_wrap`, then the Olm ratchet of
ADR 0026.

## Relay

```rust
pub trait Relay: Send + Sync {
    async fn publish(&self, to: &PeerKey, sealed: Vec<u8>) -> Result<(), RelayError>;
    async fn subscribe(&self, me: &PeerKey, since_ms: i64) -> Result<Subscription, RelayError>;
}
// Subscription yields Delivered { sealed: Vec<u8> }; the sender is known only after Seal::open.
```

`publish` returning `Ok` means the relay took the message, not that the controller has it. Test: `testing::InMemoryRelay`,
with `Faults { delay_ms, drop_per_mille, duplicate_per_mille, reorder_per_mille, retention_ms }`, `add_offline_window`, a seed, and no enforcement of expiry
(FR-020). Production: an adapter over `nostr-sdk`, out of this spec.

## Blob store

```rust
pub trait BlobStore: Send + Sync {
    fn place(&self) -> String;                                   // where the next file goes, e.g. a server
    async fn put(&self, place: &str, sha256: &str, ciphertext: Vec<u8>) -> Result<String, BlobError>; // its url
    async fn delete(&self, place: &str, sha256: &str) -> Result<(), BlobError>;
}
```

`sha256` is the lower-case hex SHA-256 of `ciphertext`, computed by the host core; the adapter refuses a server whose
answer names another hash. The host stores `place` with the output before the first `put`, so a file is deleted where it
was put even after the setting changed or the host restarted. Putting the same bytes again is allowed and gives a working
url; deleting a file the server does not have is not an error. `put` and `delete` end within the chat's transfer bounds
(`contracts/blossom.md`, "HTTP client"); a call that does not is an error. The host core encrypts (HXCF v1) before `put`;
the seam sees only ciphertext and never the file key. Test: `testing::InMemoryBlobStore`, which records every `put` and
`delete`, serves the bytes for a url, and can be told to fail the next calls or hold a `put` until the test releases it.
Production: a Blossom adapter (spec 072, `contracts/blossom.md`), out of this spec. Its signing key is the adapter's
decision: many servers accept only a known key, which favours a key of the agent host's own (never the chat's, whose files
a sweep must not touch); a key per file keeps the server from linking a host's files. With a key of its own, and where the
server offers `GET /list/<pubkey>`, the adapter may also delete every file of that key older than 24 hours, as a safety net
beside the deletion by place and hash.

## Agent

```rust
pub struct AgentSession {
    pub driver: Box<dyn AgentDriver>,
    pub control: Arc<dyn AgentControl>,   // a cloneable handle
}

pub trait AgentLauncher: Send + Sync {
    async fn start(&self, spec: StartSpec) -> Result<AgentSession, StartError>;
}                                           // StartSpec { project_dir, agent, prompt, worktree }

pub trait AgentDriver: Send {
    async fn next_line(&mut self) -> Option<String>;     // None when the agent has ended
}

// Cloneable handle; its writer/control worker is independent of the pending output read. It MUST take
// `interrupt` and `stop` while another call on the same handle is still running; the host never runs two
// `answer`/`instruct` calls of one session at once (contracts/protocol.md, "Delivery to the agent").
// `answer` fails with `AgentError::AlreadyAnswered` when the question was answered at the machine
// before the call reached the agent (spec FR-012a); any other failure is `AgentError::Failed`.
pub trait AgentControl: Send + Sync {
    async fn answer(&self, request_id: &str, text: &str) -> Result<(), AgentError>;
    async fn instruct(&self, text: &str) -> Result<(), AgentError>;
    async fn interrupt(&self) -> Result<(), AgentError>;
    async fn stop(&self) -> Result<(), AgentError>;
}
```

`project_dir` is resolved by the host from its project map, never taken from a command. Test: `testing::FakeAgent`, built
from a script. Production: the adapters of step 2.

### Host line format (provisional, version 1)

One JSON object per line. The host reads only this; adapters translate a vendor's own stream into it. Output readers buffer
complete lines independently of the control writer; `next_line` may wait while `AgentControl` delivers commands. Cancelling a
read must preserve complete lines already written by the agent.

```text
{"t":"text","text":"..."}
{"t":"toolCall","name":"...","input":"..."}
{"t":"toolResult","name":"...","text":"...","bytes":N}
{"t":"question","request":"r1","kind":"question|approval","prompt":"...","options":["..."]}
{"t":"finish"}
{"t":"copy","parentSession":"<session UUID>"}
{"t":"answered","request":"r1"}
{"t":"input","text":"..."}
```

`answered` and `input` (amendment 2026-12-22, spec FR-012a and FR-012b) report what the person did at the machine, never
what the host delivered through `AgentControl`: `answered` that a question was answered there, `input` the text typed there
outside a question. An adapter that cannot tell the two apart MUST NOT emit them. The host takes an `answered` line for an open request, or for one answered by a controller whose answer is not delivered yet (waiting in the queue, then cancelled, or with its call still running); for any other request the line is a `raw` step. An `input` line becomes an `input` event by the machine.

A `copy` line that the host takes is metadata, not a transcript step. The host takes the first eligible `copy` line of a session without a parent: `parentSession` must name another session on this host, and the link must make no cycle. It sets the session's `parent_id` and appends
`linked` (`parentId`) in one transaction. An ineligible `copy` line is recorded as a `raw` step and does not prevent a later eligible line from linking the session. After a link is recorded, any further `copy` line is ineligible and recorded as a `raw` step. A line that does not parse is recorded as a `raw` step and the session continues. A process that ends without
`finish` is a crash (`state error`, reason `crashed`).

## Fake agent script

```rust
Script::new()
    .text("looking at the failing test")
    .tool_call("read_file", "src/lib.rs").tool_result("read_file", big_text(10 << 20))
    .ask("r1", "Which branch?")        // waits for an answer from the host
    .malformed_line()
    .copy_of(parent_session)
    .finish()                          // or .crash()
```

Steps can also wait for the test (`.pause("point-a")`, released by the harness) so a test can hold the session at "a question
is open" while it moves the clock.
