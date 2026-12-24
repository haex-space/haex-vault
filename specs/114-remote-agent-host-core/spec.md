# Feature Specification: Remote agent host core

**Feature Branch**: `docs/114-remote-agent-host-core`

**Created**: 2026-12-05

**Status**: Implemented (steps 0 and 1 of the design; steps 2 to 6 are their own specs); the amendment of 2026-12-22 (FR-012a, FR-012b) is specified, not built

**Input**: User description (operator, 2026-12-05): steps 0 and 1 of
[the remote agent host design](../../docs/plans/2026-12-05-remote-agent-host-design.md). Step 0 is the spikes that settle the
open questions of the design. Step 1 is the core of the agent host: the message protocol (a sealed envelope with session id,
per-session sequence number, nonce, issued-at and expiry), the session model and the host-side transcript store, driven by a
fake agent that prints structured output, over an in-memory relay. No pairing, no adapters for the real CLIs, no phone
interface yet.

**Amendment input** (operator, 2026-12-22): a session goes on at the machine while a phone follows it, so the host must
not act on what the phone sent for a state that is gone. When the same question reaches the machine and the phone, the
first answer counts, whichever device it came from: an answer given at the machine closes the question for the phone, and
a later answer from the phone is refused. An instruction from the phone that was written before someone else (the person
at the machine or another device) gave input to the session, and arrives after it, is refused as outdated, not carried
out late.

## Clarifications

### Session 2026-12-05 (operator)

- This spec covers steps 0 and 1 of the design only. Out of scope, each a later step or spec: pairing and the verification
  code (step 3), adapters for Claude Code and Codex (step 2), project allowlist management and hardening (step 3), the agent
  view on the phone and its notification (step 4), hooks for sessions started by hand (step 5), the host without a vault and
  the agent watch (step 6), and background work and waking on Android and iOS (a separate spec shared with file sync).
- The core is driven by a **fake agent** and an **in-memory relay**, so that every rule can be tested without a CLI, a
  network or a phone. The two are test infrastructure that all later steps reuse.
- Version 1 sends one event per step. Partial live text is a later option and not part of this spec.
- Validity of messages as in the design: events and questions 30 days, an answer to a question and an instruction,
  interrupt or stop on an existing session 24 h, **starting a session** 10 min by default.
- Transcripts stay on the host. They are not vault data and are never synced. (Amended 2026-12-09: an output fetched as
  a file leaves the host encrypted, for 24 hours; see FR-016.)
- The expiry lives inside the sealed envelope and is checked by the host. Neither the relay nor the outer time of a
  message is trusted for it.

### Session 2026-12-06 (operator, after the analysis of spec 114)

- Q: How is every event kept inside a recovery page (an event body of at most `MAX_RECOVERY_ITEM_BYTES`)? → A: Field caps
  plus a build-time check: `title` and `branch` at most 256 bytes, a request's prompt preview at most 2 KiB, its options
  preview at most 2 KiB, each shortened at a UTF-8 boundary and marked `truncated`; a body that is still over
  `MAX_RECOVERY_ITEM_BYTES` is reduced to a preview plus its `outputId`.
- Q: What keeps `results` and `command_log` from growing without limit under periodic `list` polling? → A: Results are
  removed after 30 days, and for `list`, `resultHistory`, `history` and `output` only the outcome and the cursor are kept;
  log rows of state-changing commands and of every refusal are kept until the person deletes them, rows of accepted
  read-only commands are removed after 30 days.
- Q: How often does the controller reconcile with `list`, and when does the host raise `time_high_water_ms`? → A: The
  controller reconciles on (re)connect, every 30 seconds while connected and after each detected gap; the host raises and
  persists the mark at every incoming command and by a 60-second tick. Both intervals are parameters that the manual clock
  drives in tests.
- Q: What is the name of the host's "session"? → A: In code and on the wire it stays `session`; the glossary term is
  **Host session**, and "session" alone is to be avoided in the glossary (CONTEXT.md already uses it for the chat's Active
  Session, the window manager's Sitzung and the vault session).

### Session 2026-12-07 (operator, before PR D)

- Q: Can a person decide on a request whose prompt or options were shortened? → A: No. When a preview is shortened, the
  whole request is stored as an output and the `request` event carries its `outputId`; a controller MUST NOT offer an
  answer to a request marked `truncated` until it has fetched the complete request with `output`. The host cannot know what
  a person has read, so the rule binds the controller. The `output` command is therefore part of the request slice, not of
  the large-output slice.
- Q: In which order do accepted commands reach the agent? → A: Through one bounded queue per session, in the order the
  host accepted them, delivered by one worker; the intake never waits for the agent. `interrupt` and `stop` take priority:
  they are delivered at once, also while another control call is still running, and every command of that session still
  waiting in the queue is cancelled (log outcome `cancelled`). A command that would overfill the queue is refused
  `limitReached`. A cancelled `answer` closes its request, because the agent never received it; the details are in
  contracts/protocol.md, "Delivery to the agent".

### Session 2026-12-07 (operator, before PR E)

- Q: How does the link of a copy reach the controller, when `created` (event 1) is already written before the agent says
  that its session is a copy? → A: With an event of its own, `linked` (`parentId`). The host takes the first `copy` line of
  a session that has no parent yet, if the parent is another session on this host and the link makes no cycle: it sets
  `parent_id` and appends `linked` in one transaction. Any other `copy` line is kept as a `raw` step. `list` shows the link
  through `parentId`, the transcript through `linked`.
- Q: What does FR-013 mean for the outbox? → A: Each pass takes the due messages in turns across streams (a session's
  events to one controller, or one controller's results): first the oldest of every stream, then the second, and so on,
  each stream in sequence order. While the relay takes messages, a backlog of one session therefore does not delay a new
  event of another; when it refuses one, the rest of the pass is put off for all streams, as before.

### Session 2026-12-09 (operator, before PR F2)

- Q: Why is a large output fetched in chunks, when the chat sends too-long text as a file? → A: It is not any more. An
  output is fetched whole with one `output` command, as the chat does: the host encrypts it as an HXCF v1 file (contract of
  spec 072, `contracts/blossom.md`), uploads it only when it is fetched, and the result carries `url`, `sha256`, `key` and
  `size`. The `offset`/`length` chunking is removed; this applies to the whole of a shortened request too.
- Q: Does a small output also go through a file? → A: No. An output of at most `OUTPUT_INLINE_BYTES` (8 KiB) comes whole
  in the result (`bytes`, base64); only a larger one is uploaded as a file.
- Q: What happens when the same output is fetched again? → A: It is uploaded once and the reference is reused. The host
  keeps the reference (`url`, `sha256`, `key`, upload time) with the stored output, so that it survives a restart;
  fetches that arrive while the upload runs wait for the same upload. No new table: the reference lives in columns of
  `outputs`.
- Q: How long does an uploaded output stay on the server? → A: 24 hours. The 60-second tick deletes each file 24 hours
  after its upload and clears the reference; a failed delete is retried at the next tick. A later fetch uploads anew.
  Blossom has no lifetime for a blob (the `expiration` tag bounds only the authorisation), so the host deletes, as the
  chat does.
- Q: What does a controller get when the host restarts while the upload for its fetch runs? → A: A result `refused` with
  reason `hostRestarted`, appended by the recovery for every fetch still waiting, so every command keeps exactly one
  result. A failed upload is refused `blobUnavailable`.

### Session 2026-12-10 (operator, before the polish PR, T069)

- Q: How is what a sender not on the list can cost the host bounded, when keys are free to mint? → A: Such a sender gets
  the `notAllowed` result only for its first command. The first `UNLISTED_SENDERS_MAX` (32) senders recorded each get one
  individual row and one result, even if the row limit fills before that sender's first command; every later sender is
  counted in one shared row and gets no result. Messages that are no command count the same way. At most 32 results and
  33 rows, whatever is sent.

### Session 2026-12-23 (operator, amendment: answer at the machine, outdated instructions)

- Q: A controller's answer was accepted and waits for the agent, and then the person answers the same question at the
  machine. Which answer counts? → A: The one that reached the agent first. The machine's answer counts; the waiting
  controller answer is cancelled and the controller learns "answered at the machine". An answer that the agent already
  received cannot be overtaken by the machine.
- Q: Which input of someone else makes an instruction outdated? → A: An answer, an instruction or an interrupt from
  another controller, and any input at the machine (an answer or text typed there). The agent's own output does not
  count, nor does the sender's own input.
- Q: Does the event that records an input carry its text? → A: Yes, shortened like a step: an instruction's text and text
  typed at the machine, capped and marked `truncated` with an `outputId` that `output` fetches whole (FR-016, FR-017); an
  interrupt has no text. A controller can show the whole conversation, also what was typed elsewhere.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Events arrive in order and without loss, also after an absence (Priority: P1)

A controller (later the phone) follows a session of the host. It may be offline for hours and the relay may duplicate,
reorder, delay or drop messages. The controller's view of the session is always the ordered, complete list of the session's
events, each once.

**Why this priority**: This is the reason for choosing a store-and-forward transport. Without a correct catch-up every
later step shows the wrong progress.

**Independent Test**: Run a scripted fake session of many steps. Take the controller offline in the middle, let the relay
misbehave, bring the controller back. Compare its view with the host's transcript.

**Acceptance Scenarios**:

1. **Given** a running fake session and a connected controller, **When** the agent takes 20 steps, **Then** the controller
   holds events 1 to 20 of that session in order, each once.
2. **Given** the controller is offline while steps 9 to 15 happen after answering the question at step 8, **When** it returns
   and compares its last applied sequence with the latest sequence in `list`, **Then** it asks for the missing range and
   receives exactly the missing events and then the live ones, with no gap and no duplicate.
3. **Given** the relay duplicates and reorders messages, **When** they arrive, **Then** the controller's list is the same
   as without the interference.
4. **Given** the relay drops event 12, **When** the controller sees event 13 first, **Then** it recognises the gap, asks
   the host for the range, and receives event 12.
5. **Given** the relay drops the final event while the controller remains connected, **When** its periodic `list`
   reconciliation finds a higher latest sequence, **Then** it requests `history` and applies the missing final event.
6. **Given** the controller was away longer than the relay keeps events, **When** it returns, **Then** it still receives
   everything from the host's transcript.

---

### User Story 2 - The host acts only on valid commands (Priority: P1)

A command that is stale, replayed, from an unknown sender, or aimed at a question that is closed has no effect. A command
that is valid is carried out once. Every command, accepted or refused, gets an answer with a reason and is logged.

**Why this priority**: The host is, in effect, code execution on the machine. The rules of validity are the security of
the whole feature and must hold before any real agent is attached.

**Independent Test**: A matrix of commands against a controllable clock: one case per row of the validity table and per
refusal reason, each checked for "no effect" or "effect exactly once".

**Acceptance Scenarios**:

1. **Given** an open question of a session, **When** a valid answer arrives, **Then** the agent continues, the host
   answers "accepted" and emits an "answered" event.
2. **Given** the question is already closed, **When** an answer arrives, **Then** it is refused as "not open" and nothing
   else happens.
3. **Given** two controllers answer the same question, **When** both arrive, **Then** the first valid one wins and the
   second is refused as "already answered".
4. **Given** a start command older than the start validity (10 min by default), **When** it arrives, **Then** it is
   refused as "expired" and no agent starts; **When** the same wish is sent again with fresh time and nonce, **Then** it is
   accepted.
5. **Given** an accepted or refused message, **When** the same message (same nonce)
   arrives again within its validity, **Then** it is refused as a replay for that same sender; this also holds after the
   host restarted in between.
6. **Given** a message whose expiry has passed but the relay delivered it, **When** it arrives, **Then** it is refused;
   **Given** a message past its expiry by less than the clock skew tolerance, **Then** it is accepted.
7. **Given** a sender that is not on the host's list of accepted controllers, **When** it sends any command, **Then** it
   is refused and logged.
8. **Given** a start command that names an unknown project id or an agent the host does not list, or carries a path or a
   command line, **When** it arrives, **Then** it is refused; a path or command line from the controller is never
   interpreted.
9. **Given** an unexpired start command whose own validity is longer than the host's start validity, **When** it arrives,
   **Then** it is refused as `validityTooLong`; if that command is also expired, **Then** `expired` takes precedence.
10. **Given** an open question that reached both the machine and a controller, **When** the person answers it at the
    machine, **Then** the host emits "answered" by the machine, and an answer from the controller that arrives later is
    refused as "already answered".
11. **Given** a controller's answer that was accepted and still waits for the agent, **When** the person answers the same
    question at the machine first, **Then** the controller's answer is cancelled and never reaches the agent, and the host
    emits "answered" by the machine.
12. **Given** a controller that knew a session up to event N and sent an instruction, **When** the instruction arrives
    after someone else gave input to the session (an event above N: input at the machine, or an answer, instruction or
    interrupt of another controller), **Then** it is refused as `outdated` and never reaches the agent; **When** only
    the agent wrote events above N, or only that controller's own input, **Then** it is accepted.

---

### User Story 3 - Several sessions on one host stay apart (Priority: P1)

One host runs several sessions at once. Each has its own id, its own sequence of events and its own questions, and nothing
of one can be mistaken for another.

**Why this priority**: The operator runs several agents at the same time, often on one machine. A mix-up would send an
answer to the wrong agent.

**Independent Test**: Run three fake sessions in parallel with interleaved events and questions; check each session's view
separately and try cross-session answers.

**Acceptance Scenarios**:

1. **Given** three running sessions, **When** their events interleave on the relay, **Then** the controller reconstructs
   each session's ordered list separately.
2. **Given** an open question in session A, **When** an answer arrives that carries session A with the request id of
   session B, **Then** it is refused.
3. **Given** a controller is catching up on a long session A, **When** session B changes state, **Then** that change is
   visible without waiting for A's catch-up to end.
4. **Given** a session that is a copy of another (the fake agent can simulate one), **When** the controller lists
   sessions, **Then** the copy has its own id and a link to the original, in `list` and as a `linked` event in its
   transcript.

---

### User Story 4 - The transcript survives a restart, and large output comes as a file (Priority: P2)

The host keeps every event of every session on its machine. After a restart nothing is lost and no number is used twice.
A large output does not travel inside one event; it is fetched as an encrypted file, as the chat sends too-long text.

**Why this priority**: History on demand is the substitute for syncing transcripts to the phone; it must be dependable
before a real agent writes into it.

**Independent Test**: Restart the host at random points of a scripted session; fetch a large output as a file, decrypt it
and compare bytes.

**Acceptance Scenarios**:

1. **Given** a session in progress, **When** the host restarts, **Then** every earlier event is still there and new events
   continue the sequence without reusing a number.
2. **Given** the agent of a session cannot be reattached after the restart (as for a fake agent), **When** the host starts,
   **Then** the session ends with state "error" and a reason, its open questions are closed, and a controller learns this
   when it returns.
3. **Given** a step with a very large output, **When** the event is sent, **Then** it carries a shortened result with a
   mark that more exists, and fetching the output gives a file reference whose decrypted bytes are exactly the original;
   a second fetch within 24 hours gives the same reference without a second upload.
4. **Given** an ended session, **When** the controller asks for its history from event N, **Then** it receives all events
   from N.

---

### User Story 5 - The open questions of the design get evidence (Priority: P2)

Before the later steps are built, the questions the design left open are answered by trying them, each with a written
result that says whether the design stands, must change, or is blocked.

**Why this priority**: Steps 2 to 6 rest on these answers (the real adapters, hooks, background work). A wrong assumption
found late costs a rebuild. The spikes do not block the protocol work and should run early and in parallel.

**Independent Test**: A reviewer reads one note and can decide to accept the design assumption or reopen the design,
without repeating the spike.

**Acceptance Scenarios**:

1. **Given** the operator's relays, **When** the relay spike is done, **Then** the note gives round-trip time under
   normal use, the largest event accepted, the rate before throttling, whether an expiry mark is honoured, and whether
   non-stored events pass.
2. **Given** the installed Claude Code, **When** the hook spike is done, **Then** the note gives the time limit of a
   permission hook and what the agent does after it, whether a stop hook can deliver a new instruction, and whether the
   hook payload carries the session id.
3. **Given** a session started by hand in VS Code, **When** the resume spike is done, **Then** the note says whether the
   background resume continues that session or starts a copy, and what the session listing shows for it.
4. **Given** the installed Codex, **When** the attach spike is done, **Then** the note says whether a second client, and
   the VS Code extension, can attach to the same app server.
5. **Given** the operator's Android phone, **When** the background spike is done, **Then** the note records what happens
   to a relay connection in Doze with and without a foreground service. It is a measurement for the separate background
   spec, not a solution.
6. **Given** the chat transport (gift wrap, ratchet, outbox, keep-alive, verification), **When** the reuse assessment is
   done, **Then** the note lists what a participant without a vault identity can use as it is, what needs change, and
   what is missing.

### Edge Cases

- Clock skew beyond the tolerance between host and controller: messages are refused with a reason that names the skew, not
  silently dropped.
- The host's clock jumps backwards: no sequence number or nonce check relies on the wall clock alone.
- A `history` request whose `after` sequence is greater than the session's latest sequence is refused as
  `rangeBeyondLatest`; an unknown session is refused as `unknownSession`. Neither case crashes the host.
- A message of an unknown type: logged and ignored, never fatal.
- A flood of commands from senders not on the list, each under a new key: at most 32 `notAllowed` results and 33 log rows
  in all (FR-009, FR-010); senders on the list are not affected.
- The host restarts while an accepted command is being delivered to an agent and cannot know whether it took effect: the
  session ends with state `error`, and the host does not replay the command.
- The agent prints a malformed line: it is recorded as raw output in the transcript and the session goes on.
- A question is answered at the machine and from a controller at about the same time: the answer that reached the agent
  first counts (FR-012a); the other is cancelled or refused, never delivered as a second answer.
- A phone was offline for hours with an instruction queued, while the session went on at the machine: the instruction
  arrives within its 24 h validity but is refused `outdated` (FR-012b), not carried out late.
- The store cannot be written (disk full): see FR-018.
- An event would exceed the size the relays accept: it is shortened and marked, never split into an unordered pile.
- Nonces of accepted commands are remembered for as long as the commands could still be valid, then removed, so the store
  of nonces stays bounded.
- A start command arrives while the host is at the limit of parallel sessions it was configured with: refused with a
  reason.

## Requirements _(mandatory)_

### Functional Requirements

**Protocol**

- **FR-001**: Every message between controller and host MUST carry, inside its sealed part: a session id (or none for
  host-wide messages), a sequence number in the stream defined in FR-005, a type, a nonce, an issued-at time and an expiry.
- **FR-002**: The receiver MUST refuse a message whose expiry has passed, allowing a clock skew tolerance, and MUST NOT
  rely on the relay or on the outer time of the message for this.
- **FR-003**: The default validity MUST be: events and questions 30 days; an answer to a question and an instruction,
  interrupt or stop on an existing session 24 h; starting a session 10 min. Only the validity of starting a session is
  configurable by the person at the host; the skew tolerance is set once when the host store is created. The receiver MUST also refuse a message whose own validity (expiry minus
  issued-at) is longer than the maximum for its type, and one issued ahead of its own clock by more than the tolerance.
- **FR-004**: The host MUST refuse a command from a sender whose nonce it has seen before in a command, accepted or
  refused, also one refused by the validity check, for as long as that command could still be valid, also after a restart of the
  host. A copy of a command refused `clockSkew` is therefore a replay also once the host clock caught up. A different sender using the same nonce is a different command. Only the first replay copy is refused with a result and log
  row; later copies get neither, so repeated delivery cannot grow the store. A command whose transaction cannot commit
  (FR-018) records no nonce; the same message sent again is evaluated anew. A refusal that says the command was not carried
  out now (`limitReached`, `storeUnavailable`), and `clockSkew`, tell the controller to send it again later as a new command, with a fresh
  nonce (contracts/protocol.md, "Nonces").
- **FR-005**: Sequence numbers MUST be assigned without reuse per sender, session and direction (with a separate
  host-wide stream when there is no session id). Host events use one sequence per session, shared by every controller;
  results use a separate host-to-controller control sequence for each recipient; commands use a separate
  controller-to-host sequence for each sender and session. The receiver MUST track each stream separately, drop duplicate
  events, detect event gaps, and reconcile every eligible session by paging through all `list` pages on (re)connect, every
  30 seconds while connected and after each detected gap. `list` MUST include ended sessions for as long as their session
  records are retained, so reconciliation can discover a dropped final event after the host ends a session. The controller
  MUST be able to ask the host for a range of a session. Periodic reconciliation MUST discover a dropped final event even
  when no later event arrives. A controller MUST repair a result gap with
  `resultHistory`; the host retains result bodies per recipient after relay acceptance, for 30 days (the validity of a
  result), and returns bounded pages inside a fresh result envelope. For `list`, `resultHistory`, `history` and `output` it
  retains only the outcome and the cursor, never the page, the bytes or the file reference. A gap in events or results is a fault to repair; a gap in commands is normal (a command can expire unsent),
  and commands are told apart from replays by the sender and nonce. This lets two controllers send commands to the same
  session without their sequence numbers colliding.
- **FR-006**: A controller MUST be able to ask for a session "after event N" and receive exactly the missing events in
  order, for as long as the host's transcript holds them, however long it was away. The host MUST return those events inside a fresh `result` envelope with current delivery validity while preserving each event's original sequence number; it MUST NOT replay an expired event envelope as if it were current.
- **FR-007**: The command set MUST be: start a session (project id, agent, prompt, worktree choice), list the sessions in
  bounded pages, recover results after a control-stream gap, answer a question, send an instruction, interrupt, stop, fetch history
  from N, and fetch a stored output whole. Every supported command MUST be answered with exactly one result, "accepted" or
  a refusal with a reason (`malformed`, `clockSkew`, `expired`, `validityTooLong`, `replay`, `unknownSession`, `rangeBeyondLatest`, `notOpen`, `alreadyAnswered`,
  `notAllowed`, `unknownProject`, `unknownAgent`, `startFieldNotAllowed`, `storeUnavailable`, `limitReached`, `blobUnavailable`,
  `hostRestarted`, `outdated`). The result of an `output` that needs an upload is appended when the upload ends (FR-016). A driver error after acceptance is
  recorded as `delivery-uncertain`, ends the session with `agentControlFailed`, and is published as a durable state event; the
  host MUST NOT retry that uncertain control call. Accepted `answer` and `instruction` commands reach the agent in the order
  they were accepted, through a bounded queue per session; `interrupt` and `stop` are delivered ahead of it and cancel the
  commands still waiting in it, as does the end of the session; a cancelled command is logged `cancelled`, and a cancelled `answer` closes its request, except one overtaken by an answer at the machine, whose request stays answered by the machine (FR-012a). A full queue refuses with `limitReached`. When local storage cannot commit a
  command, its refusal `storeUnavailable` is held and sent once the store can safely allocate a result sequence; a refusal
  that is not held, or is lost in a restart, a command of a sender not on the list beyond its first (FR-009), and a copy of a used nonce after its first (FR-004), are the exceptions to "exactly one result" (FR-018).
- **FR-008**: A command MUST NOT contain a free path or command line. A start command names a project id that the host
  looks up in its own configuration; an unknown id is refused. Its agent MUST be one the host's configuration lists; an
  unknown agent is refused as `unknownAgent` and never reaches the launcher.
- **FR-009**: The host MUST accept commands only from senders on its list of accepted controllers and refuse and log
  others, within a bound: the first `UNLISTED_SENDERS_MAX` (32) senders not on the list that are recorded each get the
  `notAllowed` result only for their first command, even if the limit has since filled; later senders and every later
  command from a recorded sender get no result. Where the list comes from in production (the signed device list) is step 3; here it is
  configured.
- **FR-010**: The host MUST write a local log of every command: sender, time, session, command type, outcome. Log rows of
  `start`, `answer`, `instruction`, `interrupt` and `stop`, and every refusal, are kept until the person deletes them; rows
  of an accepted read-only command (`list`, `resultHistory`, `history`, `output`) are removed after 30 days, so that
  periodic polling cannot grow the log without limit; rows of `output` are removed after 30 days whatever their outcome,
  because a refused `output` (`blobUnavailable`, `hostRestarted`) was accepted first; rows of a message that was logged
  and ignored (a type that is no command) are removed after 30 days as well. A command whose `storeUnavailable`
  refusal is not held or is lost in a restart (FR-018), has no log row and is named in the host's diagnostic log. A later copy
  of a used nonce after its first (FR-004) has no log row and is silently dropped. Messages of senders not on
  the list are not logged row by row: each such sender has one row with a count, its first and last time and the type of
  its last message, for at most `UNLISTED_SENDERS_MAX` senders; the messages of every further sender are counted in one
  shared row. These rows are kept until the person deletes them.

**Sessions and questions**

- **FR-011**: The host MUST mint an opaque session id for every session. A session MUST describe: title, agent, project id,
  branch, origin, control level, state (running, waiting for you, done, error) and, for a copy, a link to the original.
  A link the host learns after `created` comes as a `linked` event and takes precedence over the `parentId` of `created`.
- **FR-012**: A question or approval MUST carry the session id and a request id that is unique within the session. An
  answer is valid only for an open request of that same session; the first valid answer wins, later ones are refused, and
  the host emits an "answered" event. A controller MUST NOT offer an answer to a request marked `truncated` before it has
  fetched the complete request through its `outputId`.
- **FR-012a** (amended 2026-12-23): An answer given at the machine MUST count like any answer. The agent reports it with a
  line of its own (only for an answer the host did not deliver); the host marks an open request answered by the machine
  and emits "answered" with the machine as the one who answered, so a later answer from a controller is refused
  `alreadyAnswered`. The answer that reached the agent first wins: when the request was answered by a controller whose answer is not delivered yet (it waits in the queue, or its control call has not returned), the host marks it answered by the machine and emits "answered" by the machine, which takes precedence over the earlier "answered" of that request; a waiting answer MUST be cancelled (logged `cancelled`, never delivered), and one whose call the agent refuses because the question was answered at the machine is logged `cancelled` as well. Neither closes the request, and the session goes on; it does not end with `agentControlFailed`. An answer counts as delivered once its control call returned without an error. A report for a request that is closed, unknown or answered by a delivered controller answer is recorded as a `raw` step.
- **FR-012b** (amended 2026-12-23): An `instruction` MUST carry the sequence number of the last event of the session its
  sender knew when it was written (its basis). The host MUST refuse it as `outdated` when the session has an event above
  that basis that records input of someone else: an answer, instruction or interrupt of another controller, or input at
  the machine. Events of the agent's own output and the sender's own input do not count. A basis above the session's
  latest event is refused `rangeBeyondLatest`. Every such input MUST therefore be an event of the session: an accepted
  instruction or interrupt, an answer (FR-012, FR-012a) and input at the machine, which the agent reports with a line of
  its own. The event names who gave the input (a controller or the machine) and carries its text, shortened and marked
  like a step (FR-017); an interrupt has no text. Such an event counts from the commit that accepted the command, also when the command is cancelled or its delivery is uncertain afterwards. `interrupt` and `stop` are never refused as outdated. A refused instruction may be sent again as a new command
  with a fresh basis.
- **FR-013**: One session MUST NOT hold up the delivery or catch-up of another.
- **FR-014**: A session whose agent cannot be reattached after a host restart MUST end with state "error" and a reason,
  its open questions MUST be closed, and an accepted command whose effect is uncertain MUST NOT be replayed.

**Transcript store**

- **FR-015**: The host MUST keep every event of every session in a transcript store on its own machine, in order, across
  restarts. The store is not vault data and is never synced.
- **FR-016**: Large outputs MUST be stored whole, up to `OUTPUT_MAX_BYTES` (200 MiB, the chat's file limit); a longer one
  is stored cut and its result says so. The event carries a shortened result with a mark that more exists, and `output`
  fetches the whole output with one command. An output of at most `OUTPUT_INLINE_BYTES` (3 KiB) comes in the result. A
  larger one is encrypted as an HXCF v1 file (spec 072, `contracts/blossom.md`) and uploaded only when it is fetched; the
  result carries `size`, the plaintext `sha256` and a file reference (`url`, ciphertext `sha256`, `key`), so that a
  controller decrypts and checks it with the chat's reader. The file key, hashes and place are stored before the first
  upload attempt, so an interrupted upload is redone into the same file and the host never loses track of a file. Every
  fetch within 24 hours after the first upload attempt reuses that file; fetches during the upload wait for it. After the
  24 hours the host deletes the file and clears the reference, retrying a failed delete at the next tick; a later fetch
  uploads anew with a new key. Such an `output` is logged `accepted-pending` when it arrives; when the upload ends, one
  result is appended for every fetch that waited: `accepted` with the reference, or refused `blobUnavailable` when the
  upload failed. When the host restarts before the upload ended, the recovery appends a result refused `hostRestarted` for
  each. The details are in contracts/protocol.md, "Outputs".
- **FR-017**: No event MUST exceed the size limit set from the result of the relay spike; an event that would is shortened
  and marked. The body of every event, result and list entry MUST be at most `MAX_RECOVERY_ITEM_BYTES` when it is built, so
  that a recovery page can always carry it. The variable fields have caps: `title` and `branch` 256 bytes, a request's prompt
  preview 2 KiB and its options preview 2 KiB, each shortened at a UTF-8 boundary and marked `truncated`; a body that is
  still over the limit is reduced to a preview plus its `outputId`. Whenever a request's prompt or options preview is
  shortened, the complete request (prompt and options) MUST be stored and fetchable with `output` (FR-016) through its
  marked `outputId` reference. A complete serialized request larger than `OUTPUT_MAX_BYTES` cannot be fetched whole;
  the host MUST NOT open it as an answerable request and MUST retain its prompt only as a raw step.
- **FR-018**: When the store cannot be written, the host MUST refuse every command whose transaction cannot commit with
  `storeUnavailable`, new start commands included, and stop affected agents. It MUST NOT publish an event whose sequence
  and body have not been committed to the transcript. It MUST report the storage error in its diagnostic log and to the
  controller once the store is writable; if the host restarts first, normal recovery MUST report `hostRestarted` for the
  sessions without reusing a sequence number. Refusals are held in memory only for senders on the list of accepted
  controllers, at most `MAX_HELD_RESULTS` (256) at a time; a refusal beyond that, or one held when the host restarts, gets
  no result and no log row and expires at the controller.

**Test infrastructure**

- **FR-019**: The project MUST provide a fake agent that follows a script and produces the same kind of line-oriented
  structured output a real agent does: assistant text, tool call and result, a question needing an answer, a finish, a
  crash, a very large output, a malformed line, and a copy of a session.
- **FR-020**: The project MUST provide an in-memory relay that stores and forwards messages and can be told to delay, drop,
  duplicate, reorder, go offline, and forget messages after a retention time. It MUST NOT enforce message expiry, so that
  the host's own enforcement is what is tested.
- **FR-021**: All time-dependent behaviour (expiry, skew, retention, nonce removal, deleting uploaded output files) MUST run on a clock that tests control;
  the host MUST persist a nondecreasing clock high-water mark, raised at every incoming command and by a 60-second tick, and use it for validity and nonce pruning, so a clock rollback
  cannot revive a pruned nonce; tests control this clock, so no test waits in real time.

**Spikes**

- **FR-022**: Each of the six spike questions (US5) MUST end in a written note in the spec's research file with: the
  question, the method, the versions of the tools and the setup, the observed result, a verdict (the design stands, the
  design changes, or blocked) and the effect on later steps.

### Key Entities

- **Host**: the process on a machine that runs sessions and answers controllers. Holds the transcript store, the list of
  accepted controllers and the project configuration.
- **Controller**: whoever sends commands and reads events, later the phone; in tests a test controller with an identity
  the transport vouches for.
- **Host session** (in code and on the wire: `session`): one run of an agent, with the description of FR-011. Host events share the host's sequence in the
  host-to-controller direction; commands have separate sequences for each controller in the controller-to-host direction.
- **Envelope**: the sealed part of a message with the fields of FR-001.
- **Event**: a stored message from host to controller: session created or ended, state change, a step (assistant text,
  tool call or result, shortened), a question or approval, "answered", a request closed, a copy linked, an input
  (an instruction or interrupt of a controller, or input at the machine, with its text shortened).
- **Command**: a message from controller to host, from the set of FR-007.
- **Result**: the host's answer to one command, retained per recipient (FR-005, FR-007).
- **Control stream**: the stream without a session id on which `start`, `list` and `resultHistory` travel and the host's
  results come back, numbered separately for each controller.
- **Request**: an open question or approval of a session, with a request id; open until answered or closed.
- **Transcript store**: the host's local, ordered record of all events and the whole outputs.
- **Fake agent**, **In-memory relay**: test infrastructure of FR-019 and FR-020.
- **Spike note**: the written result of one spike question.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: In 1,000 randomised scripted runs, with the relay duplicating, reordering, dropping and going offline at
  random, using the file-backed SQLite store and a deterministic in-process relay, the controller's list of events per
  session equals the host's transcript in 100% of the runs.
- **SC-002**: A controller that was away during 10,000 events of a session catches up completely and receives each event
  exactly once.
- **SC-003**: Of the commands in the test matrix (at least one per row of the validity table and per refusal reason, 30 or
  more), none that should be refused has any effect, each is refused with its reason, and each is in the host log
  (`storeUnavailable` once the store is writable again).
- **SC-004**: A start command is accepted at 9 min 59 s and refused at 10 min 01 s (with the default validity and a skew
  tolerance of zero in that test), and the same holds for the other validity rows at their limits.
- **SC-005**: Over 100 restarts of the host at random points of scripted sessions, no sequence number is reused, no stored
  event is lost, and no nonce accepted before the restart is accepted again.
- **SC-006**: A large output of 10 MB fetched as a file is, decrypted with its key, byte-identical to the original; a second
  fetch within 24 hours reuses the upload, the file is deleted 24 hours after its first upload attempt; and no event exceeds
  the size limit.
- **SC-007**: The whole suite runs without a network, without a real CLI and without waiting in real time, and finishes in
  under one minute on a developer machine. Persistence and restart tests use the production SQLite store on a temporary
  file; restart cases close and reopen that same database. Relay and clock behavior use deterministic in-process fakes.
- **SC-008**: Each of the six spike questions has a note with a verdict, and a reviewer can say for each whether the design
  stands, changes or is blocked without repeating the spike.

## Assumptions

- The sender of a message is vouched for by the transport. In this spec the in-memory relay supplies a test identity; the
  production check against the signed device list is step 3.
- The envelope rules (FR-001 to FR-005) do not depend on how the message is sealed. Whether the seal and ratchet of the
  chat are used or a test seal with the same observable properties (unreadable to the relay, sender authenticated) is
  decided in the plan, after the reuse assessment of US5 scenario 6.
- The clock skew tolerance defaults to 2 minutes and is configurable only when a host store is created; the value is persisted
  and cannot be changed for that store's lifetime, even after nonce pruning.
- The host keeps a transcript until the person deletes it. It is stored with the same user-only protection as the
  transcripts the vendors' own tools keep on that machine; encryption at rest is a later decision. A transcript may hold
  source code and secrets, which is why it is never synced.
- Until the relay spike gives the real limit, events stay below a conservative size set in the plan; the largest output
  that comes inside a result is set there too.
- Uploading goes through a seam (`BlobStore`) that is replaced by an in-memory fake in this spec. The Blossom adapter, the
  server it uses and the key that signs its uploads and deletes are a later step; the file format is the chat's HXCF v1,
  so a controller decrypts it with the chat's code. The server cannot read a file (its key travels only inside the sealed
  result), but it learns its size, the time and the host's network address; which key signs the uploads (one of the agent
  host's own, or one per file) is decided with the adapter (contracts/seams.md).
- A whole request over `OUTPUT_INLINE_BYTES` now needs the blob server before it can be answered (FR-012): while the
  server is down, such a request stays open until it is fetched or closed. Shorter requests do not depend on it.
- Only control level 1 (led, see the design) is simulated; the fake agent behaves like an agent the host started itself.
  Levels 2 and 3 come with step 5.
- The spikes need the operator's own setup (relays, Claude Code, Codex, VS Code, an Android phone) and produce notes, not
  production code. A throwaway program is allowed for measuring and is not kept in the product.
- The existing chat transport is not changed by this spec.
- Where the host's code lives (inside the vault process or as a separate crate) and how it is wired to the vault is decided
  in the plan.
