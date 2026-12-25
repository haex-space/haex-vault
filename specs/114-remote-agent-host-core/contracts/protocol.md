# Contract: the message protocol, version 1

The wire form between a controller and a host. It is carried by a transport (a relay) after sealing, and does not depend on
either. Rust types are in `agent_host::protocol`; nothing here is exposed to the frontend in this spec.

## Envelope

JSON, UTF-8, the plaintext inside the seal. The sender's key comes from the seal (`Seal::open`), never from a field.

```text
Envelope {
  v: 1,
  session: string | null,    // session id (UUID), or null for the control stream
  seq: number,               // sequence in the stream defined below; from 1; no reuse
  type: string,              // see the tables below
  nonce: string,             // 128 random bits, base64url, no padding
  issuedAt: number,          // ms since the Unix epoch, sender's clock
  expiresAt: number,         // ms since the Unix epoch
  body: object               // depends on type
}
```

A receiver logs and drops an envelope it cannot parse or whose `v` is unknown. The host persists a time high-water mark and
validates against `max(clock.now, highWater)`; a clock rollback never makes an expired message current again. For a parseable
envelope, it refuses the message when (in this order): `issuedAt` is ahead of effective time by more than the skew tolerance
(`clockSkew`); `expiresAt` is earlier than effective time minus the tolerance (`expired`); `expiresAt - issuedAt` is longer than
the maximum for the type (`validityTooLong`). Thus `expired` takes precedence when a message is both expired and overlong. A
supported command with an invalid body is refused as `malformed`.

## Streams and numbering

| Stream                      | Session | Carries                                                           | Numbered by                              | Gaps                                          |
| --------------------------- | ------- | ----------------------------------------------------------------- | ---------------------------------------- | --------------------------------------------- |
| Control, host to controller | `null`  | `result`                                                          | the host, separately for each controller | `resultHistory` fetches a missing range       |
| Control, controller to host | `null`  | `start`, `list`, `resultHistory`                                  | each controller, in its own stream       | allowed (a command may expire unsent)         |
| Session events              | the id  | transcript events (below)                                         | the host                                 | none: the controller asks for a missing range |
| Session commands            | the id  | `answer`, `instruction`, `interrupt`, `stop`, `history`, `output` | each controller, in its own stream       | allowed                                       |

Duplicates of events are dropped by `(session, seq)`; duplicates of commands by `(sender, nonce)`. Two controllers on one
session have two command streams, so their numbers cannot collide; every controller is sent the same events with the same
numbers. Results use a host-to-controller control stream scoped to the recipient. A connected controller pages through all
`list` results on (re)connect, every 30 seconds while connected and after each detected gap, comparing each eligible
session's last applied event sequence with its latest sequence and requesting `history` for any gap;
sequence-gap detection alone cannot discover a lost final event.

Every result body is retained by recipient and sequence after its outbox row is accepted by the relay, for 30 days (the validity of a result); for `list`, `resultHistory`, `history` and `output` only the outcome and the cursor are retained. If a controller detects
a control-stream gap, it sends `resultHistory` with the last contiguous result sequence and a page limit of at least two; smaller limits are `malformed`.
The fresh result contains retained original results above that sequence, including their original sequence numbers; it fills
gaps without replaying expired envelopes. Pages are ordered and bounded to `MAX_EVENT_BYTES`; every event body, result body,
and list entry is capped at `MAX_RECOVERY_ITEM_BYTES = 5 KiB`, leaving room for recovery-envelope overhead inside the 6 KiB
envelope limit. The cap applies when a body is built: `title` and `branch` are at most 256 bytes and a request's prompt and options previews at most 2 KiB each, shortened at a UTF-8 boundary and marked `truncated`. Recovery builders MUST also enforce the serialized response limit. Each page advances to the last item it
includes while entries remain; if the next item cannot fit even on an empty page, the host returns a bounded error and MUST
NOT return a non-advancing page. The controller repeats with the last sequence it applied until there is no next page. A retained result for `resultHistory` includes its outcome and cursor
but omits its embedded page, which can be fetched again with a fresh nonce; this keeps nested recovery data bounded. If it
resends a command
and receives `replay`, it recovers that command's original outcome with `resultHistory` (or finds its effect with `list` or
`history`).

## Validity

| Type                                                                                              | Maximum `expiresAt - issuedAt` | Default | Configurable     |
| ------------------------------------------------------------------------------------------------- | ------------------------------ | ------- | ---------------- |
| Events (`created`, `state`, `step`, `request`, `answered`, `closed`, `linked`, `input`), `result` | 30 days                        | 30 days | no               |
| `answer`, `instruction`, `interrupt`, `stop`, `history`, `output`, `list`, `resultHistory`        | 24 h                           | 24 h    | no               |
| `start`                                                                                           | the host's start validity      | 10 min  | yes, at the host |

The skew tolerance defaults to 2 minutes and is configurable when the host store is first created. It is persisted with the
store and cannot change during that store's lifetime, even after replay-protection data has been pruned.

## Commands (controller to host)

| Type            | Body                                                                    | Effect                                                                                                                                                                                        |
| --------------- | ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start`         | `project` (identity, research R9), `agent`, `prompt`, `worktree` (bool) | Starts a session if the project and the agent are on the host's lists and the limit is not reached. A `path` or command-line field refuses as `startFieldNotAllowed`; it is never interpreted |
| `list`          | `after` (cursor, optional), `limit`                                     | One bounded page of all retained sessions, including ended ones, and their last sequence numbers, with `nextCursor` or null                                                                   |
| `resultHistory` | `after` (last contiguous result seq), `limit`                           | One bounded page of retained result bodies above `after`, with original seqs and `nextAfter` or null                                                                                          |
| `answer`        | `requestId`, `text`                                                     | Answers an open request of the session                                                                                                                                                        |
| `instruction`   | `text`, `basis` (seq)                                                   | Passes text to the agent, unless someone else gave input after event `basis` (see "Outdated instructions")                                                                                    |
| `interrupt`     | `{}`                                                                    | Interrupts the current step; open requests close with `interrupted`; delivered ahead of the queue, it cancels the session's commands still waiting in it                                      |
| `stop`          | `{}`                                                                    | Ends the agent; the session ends `done` with reason `stopped`; delivered ahead of the queue, it cancels the session's commands still waiting in it                                            |
| `history`       | `after` (seq), `limit`                                                  | The events of the session with a sequence number above `after`                                                                                                                                |
| `output`        | `outputId`                                                              | The whole of a stored output of the session (see "Outputs"); an `outputId` the session does not have is `malformed`                                                                           |

## Results (host to controller, control stream)

Every command gets exactly one `result` (sent on the control stream even for a session command), except a
`storeUnavailable` refusal that is not held or is lost in a restart (below), and the commands of a sender not on the
host's list after its first, or of any such sender beyond `UNLISTED_SENDERS_MAX` (32) on record (spec FR-009); the result of an `output` that needs an
upload, and a held refusal, may follow results of later commands:

```text
result.body = { of: <nonce of the command>, outcome: "accepted" | "refused", reason?: Reason, data?: object }
```

`data` carries the new session id for `start`; `sessions` plus `nextCursor` for `list`; `results` plus `nextAfter` for
`resultHistory`; `events` and `latest` (the number of the session's last event, so that a controller sees whether more follow) for `history`; `size` (the length of the stored output), `truncated` when it was cut at `OUTPUT_MAX_BYTES`, and either `bytes` (base64, the whole output) or `sha256` (of the plaintext) and `file` (`url`, `sha256`, `key`) for `output`. `limit` is 1 through `MAX_PAGE_ITEMS` for `list` and 2 through `MAX_PAGE_ITEMS` for `resultHistory`; the host may return
fewer entries to keep each page within `MAX_EVENT_BYTES`. `list` cursors follow stable `(createdAt, id)` order. A `history` result is a fresh control-stream
envelope; its event bodies retain their original session sequence numbers, and no expired event envelope is replayed. A
message of an unknown `type` gets no result; it is logged and ignored. If the store cannot commit the transaction of a command (it
cannot be written), the command is refused `storeUnavailable`: the host records it in its diagnostic log (not `command_log`) and holds the
refusal in memory until a store probe succeeds, then appends the result and its log row; it never sends an uncommitted
sequence number. Each command tries its own transaction; there is no host-wide unavailable state. Only commands of
senders on the list of accepted controllers are held, each `(sender, nonce)` once and at most `MAX_HELD_RESULTS` (256)
at a time; any other, and one beyond that number, is only recorded in the diagnostic log and gets no result. A held
refusal is lost when the host restarts first: that command has no result and no log row and expires at the controller.
A held refusal records no nonce, because the transaction that would have recorded it did not commit: the same message
sent again after its refusal was appended is evaluated anew (see "Nonces").

### Reasons

`malformed`, `clockSkew`, `expired`, `validityTooLong`, `replay`, `unknownSession`, `rangeBeyondLatest`, `notOpen`, `alreadyAnswered`,
`notAllowed` (sender not accepted), `unknownProject`, `unknownAgent`, `startFieldNotAllowed`, `storeUnavailable`, `limitReached` (the limit of
parallel sessions, or a session's full delivery queue), `blobUnavailable` (the upload of an output failed), `hostRestarted`
(the host restarted before the upload of an output ended), `outdated` (an instruction written before someone else's
input, see "Outdated instructions").

### Outdated instructions

Amendment 2026-12-22 (spec FR-012b). `basis` is the sequence number of the last event of the session that the sender had
applied when the instruction was written. Checked in the transaction that would accept the instruction, after the
session is found open and before the queue bound: an `input` or `answered` event above `basis` whose `by` is not the
sender refuses it `outdated`, with `data.since` the sequence number of the first such event. A `basis` above the
session's latest event is `rangeBeyondLatest`; a missing `basis` is `malformed`. Events of the agent's output (`step`,
`request`, `state`, `closed`, `linked`) do not count. `interrupt` and `stop` carry no basis and are never outdated. An
`outdated` instruction spends its nonce like every refusal (see "Nonces"); the controller sends the wish again
as a new command with a fresh basis.

### Nonces

The host spends the nonce of every command of a sender on the list, accepted or refused, also one refused by the validity
check (`clockSkew`, `expired`, `validityTooLong`), in the transaction that answers it: the same message delivered again is refused `replay`, so a command runs at most once.
Only the first replay copy is answered and logged; later copies get no result and no log row. The nonce is checked
before the validity, so a copy of a command refused `clockSkew` is `replay` also once the host clock caught up; the
controller sends the wish again as a new command, with a fresh nonce and times. The nonce of an `expired` command is
pruned with the next raise of the high-water mark, as such a command can never become valid. Only a command whose transaction cannot commit
(`storeUnavailable`, above) spends no nonce.

`limitReached` and `storeUnavailable` say that the command was not carried out now and may be later: the controller sends
the wish again later as a new command, with a fresh nonce and times. Sending the same message again does not: after
`limitReached` it is refused `replay`.

### Outputs

An output is stored with at most `OUTPUT_MAX_BYTES` (200 MiB, the chat's `MAX_PLAINTEXT`); a longer one is stored cut at
that size, and its result says `truncated: true`. Times are the durable high-water mark, as for every other time rule.

- **Inline.** An output of at most `OUTPUT_INLINE_BYTES` (3 KiB) comes whole in the result as `bytes`.
- **File.** A larger output is encrypted as an HXCF v1 file (spec 072, `contracts/blossom.md`) and uploaded through the
  `BlobStore` seam (contracts/seams.md) only when it is fetched. The result carries `size` and `sha256` (of the plaintext)
  and `file` with `url`, `sha256` (of the ciphertext) and `key` (the AES key), all hex in lower case, as the chat's
  attachment carries `size`, `sha256` and `blossom`; a controller decrypts it with the chat's HXCF reader, which checks the
  plaintext `sha256`. A returned `url` is kept only when each waiting fetch's complete result fits the recovery item size;
  otherwise those fetches are refused `blobUnavailable` and the oversized URL is not stored for reuse.
- **Before the upload.** The file key (32 bytes of AES key and the 8-byte nonce prefix), the ciphertext and plaintext hashes,
  the blob store's place for the file (`BlobStore::place`) and the time are stored with the output before the first upload
  attempt begins. An attempt that did not end (a failure or a restart) is redone with the same key, place and hash, so the
  server never holds a file the host does not know about.
- **Waiting fetches.** An `output` that needs an upload is accepted and logged `accepted-pending` with its nonce when it
  arrives, with no result yet. Every fetch of the same output that arrives while its upload runs waits for that upload; the
  host keeps the waiting fetches in memory. When the upload ends, one transaction stores the `url`, appends one result
  (`accepted` with `file`) for every waiting fetch and sets their log rows `accepted`; a failed upload appends one result
  refused `blobUnavailable` for each and sets their rows `refused`; this also applies when the returned URL cannot fit
  the bounded result. A `put` that does not end within the chat's transfer
  bounds (`contracts/blossom.md`, "HTTP client") has failed.
- **Reuse.** A fetch within 24 hours after the first upload attempt gets the stored reference at once when `url` is set, and
  otherwise redoes the upload with the stored key.
- **Deletion.** Every 60 seconds the host deletes, by place and hash, each file whose first upload attempt began more than
  24 hours ago and whose upload is not running, and then clears the reference in one transaction that checks the hash is
  unchanged; a failed delete keeps the reference and is retried at the next tick. Deleting runs apart from the clock and
  prune work of the tick, so a slow server does not delay them. A fetch after the 24 hours first deletes the old file in
  the same way and then uploads anew with a new key; if that delete fails, the fetch is refused `blobUnavailable`. A
  controller that finds the file gone fetches the output again.
- **Restart.** The recovery appends, in its transaction, a result refused `hostRestarted` for every `output` still logged
  `accepted-pending` and sets its row `refused`, before it sets the other `accepted-pending` rows `delivery-uncertain`.
- **Store.** If the transaction that ends an upload cannot commit, its results are held as they are (accepted with
  `file`, or refused `blobUnavailable`), not refused `storeUnavailable`, and do not count toward `MAX_HELD_RESULTS`. Once the
  probe commits they are appended, with their log rows and the stored `file_url`, in one transaction (data-model.md).
  The file stays known by its stored hash and the tick deletes it; after a restart the recovery refuses those fetches
  `hostRestarted`.
- **Retention.** The `results` row of an `output` holds only its outcome, never `bytes` or `file`. A controller that lost
  the result fetches again with a fresh nonce and, within the 24 hours, gets the same reference. Log rows of `output` are
  removed after 30 days whatever their outcome. A refused `output` may leave the file key stored: that refusal is about
  the delivery, not about the command, which was accepted.

## Delivery to the agent

An accepted `answer`, `instruction`, `interrupt` or `stop` is logged `accepted-pending` in the transaction that accepts it;
the intake does not wait for the agent.

- `answer` and `instruction` join a bounded queue of the session and reach the agent one at a time, in the order the host
  accepted them. The bound, `CONTROL_QUEUE_LEN` (32), counts the commands waiting and the one being delivered; it is checked
  when a command is accepted, and a command over it is refused `limitReached` with no effect. `interrupt` and `stop` never
  join that queue and are never refused for it.
- `interrupt` and `stop` take priority: they reach the agent in their own order of acceptance, at once, also while another
  control call of the session is still running. Every command of the session still waiting in the queue when one of them is
  delivered is cancelled. `interrupt` closes the session's open requests with `interrupted` in the transaction that accepts
  it; commands accepted after it queue as usual. After an accepted `stop`, `answer`, `instruction` and `interrupt` of the
  session are refused `notOpen`, as they are for a session that has ended.
- A session started by `start` takes these commands from the commit of the `start`, also while its agent launches; they
  wait until the launcher returns. A `stop` accepted before the launch began ends the session `done` with reason
  `stopped` without launching the agent; its log row becomes `accepted`, and that of the `start` `cancelled`.
- When a control call returns, its log row becomes `accepted`. When it fails, it becomes `delivery-uncertain`, the session
  ends `error` with reason `agentControlFailed` and nothing is retried, unless an `interrupt` or `stop` was delivered while
  the call ran: then the error is logged and the session goes on (or ends `done`, `stopped`). An `answer` that fails with `AgentError::AlreadyAnswered` (the question was answered at the machine first, spec FR-012a) becomes `cancelled`, its request stays answered by the machine, and the session goes on. If that correction cannot be written, the host keeps it and writes it once the store can be written; a host that restarts first loses it, and the command becomes `delivery-uncertain`. An answer counts as delivered once its control call returned without an error.
- An accepted `instruction` appends an `input` event (`kind: "instruction"`, its text) and an accepted `interrupt` one
  with `kind: "interrupt"`, each in the transaction that accepts the command, so every controller sees them and their `basis` counts them. The event stays and counts also when the command is cancelled or its delivery is uncertain afterwards. An `interrupt` appends its `input` before the `closed` events of the requests it closes.
- An `answered` line of the agent (contracts/seams.md) for a request answered by a controller whose `answer` is not delivered yet marks the request answered by the machine and appends `answered` with `by: "machine"` in one transaction; an `answer` still waiting in the queue is cancelled in it (logged `cancelled`, never delivered), and one whose call is running is settled by that call (`cancelled` on `AlreadyAnswered`). A controller takes the last `answered` of a request.
- When the session ends for any reason, the commands still waiting are cancelled. A cancelled command is logged `cancelled`;
  a cancelled `answer` also closes its request (`closed` with `interrupted` when an `interrupt` cancelled it, otherwise `sessionEnded`), because the agent never received it. The exception is an `answer` overtaken by an answer at the machine (below): its request stays answered by the machine.
- The queue lives in memory. After a restart, recovery treats every `accepted-pending` `answer`, `instruction`,
  `interrupt` and `stop` as `delivery-uncertain` and delivers none of them again (an `output` waiting for its upload is
  refused, see "Outputs").

## Events (host to controller, session stream)

The tables of [data-model.md](../data-model.md) ("Events of a session") are the bodies: `created` (seq 1), `state`, `step`,
`request`, `answered`, `closed`, `linked`, `input`.

The outbox publishes the due messages of each pass in turns across streams (a session's events to one controller, or one
controller's results): first the oldest of every stream, then the second, and so on, each stream in sequence order. While
the relay takes messages, a backlog of one stream does not delay another (FR-013); at a refusal the rest of the pass is put
off for all streams, so a relay that is down is not asked again and again. A controller repairs any order the relay or a
retry changes, as for every event.

## Rules the tests pin down

1. A command from a sender with a used nonce is refused `replay`, also after the host restarted; another sender may use the
   same nonce without colliding. A nonce is used once its command was answered, also when it was refused, by the validity check too. Only the first replay copy is answered and logged; later copies get no result and no log row.
2. A valid answer to an open request is accepted once; a second is `alreadyAnswered`; one for a closed request is `notOpen`;
   one that names another session's request id is `notOpen`.
3. A `start` older than the start validity is `expired`; the same wish with new time and nonce is accepted.
4. A `start` whose own validity is longer than the start validity is `validityTooLong`.
5. A command from a sender not on the host's list is `notAllowed` and is in the log; its next command gets no result and
   only raises the count of its log row. A flood under fresh keys costs at most 32 results and 33 log rows.
6. A `history` after N returns exactly the events above N, in order, however long the controller was away; if N is greater
   than the latest sequence, it is refused as `rangeBeyondLatest`.
7. A step whose result is longer than the cap carries a shortened text with `truncated: true` and an `outputId`; `output`
   gives the stored bytes whole: inline up to `OUTPUT_INLINE_BYTES`, above as a file whose decrypted bytes equal them.
8. No event or sealed message exceeds the limits of `protocol/limits.rs`.
9. A `request` whose prompt or options preview was shortened carries `truncated: true` and the `outputId` of the whole
   request; `output` gives the stored request whole. A controller does not offer an answer to it before it
   has fetched the whole request.
10. Accepted `answer` and `instruction` commands of one session reach the agent in the order they were accepted;
    `interrupt` and `stop` overtake them and cancel those still waiting.
11. A large output is uploaded once when it is first fetched; fetches during the upload and within 24 hours after its first
    upload attempt get the same reference, and the file is deleted after those 24 hours. A failed upload gives
    `blobUnavailable` to every waiting fetch, a restart during the upload `hostRestarted`; either way every `output` gets
    exactly one result.
12. An answer given at the machine closes an open request with `answered` by `machine`; a later controller answer is
    `alreadyAnswered`. A controller answer still waiting in the queue is cancelled by it and never reaches the agent; one the agent refuses with `AlreadyAnswered` is `cancelled`; in both cases the request stays answered by the machine and the session goes on.
13. An `instruction` whose `basis` lies before an `input` or `answered` event of someone else is `outdated` and never
    reaches the agent; events of the agent's output and the sender's own input above `basis` do not refuse it.
14. An accepted `instruction` or `interrupt`, and an `input` line of the agent, each append one `input` event naming who
    gave the input, with the text shortened as a step's is.
