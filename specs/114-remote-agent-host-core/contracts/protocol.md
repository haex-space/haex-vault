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
and list entry is capped at `MAX_RECOVERY_ITEM_BYTES = 12 KiB`, leaving room for recovery-envelope overhead inside the 16 KiB
envelope limit. The cap applies when a body is built: `title` and `branch` are at most 256 bytes and a request's prompt and options previews at most 4 KiB each, shortened at a UTF-8 boundary and marked `truncated`. Recovery builders MUST also enforce the serialized response limit. Each page advances to the last item it
includes while entries remain; if the next item cannot fit even on an empty page, the host returns a bounded error and MUST
NOT return a non-advancing page. The controller repeats with the last sequence it applied until there is no next page. A retained result for `resultHistory` includes its outcome and cursor
but omits its embedded page, which can be fetched again with a fresh nonce; this keeps nested recovery data bounded. If it
resends a command
and receives `replay`, it recovers that command's original outcome with `resultHistory` (or finds its effect with `list` or
`history`).

## Validity

| Type                                                                                       | Maximum `expiresAt - issuedAt` | Default | Configurable     |
| ------------------------------------------------------------------------------------------ | ------------------------------ | ------- | ---------------- |
| Events (`created`, `state`, `step`, `request`, `answered`, `closed`), `result`             | 30 days                        | 30 days | no               |
| `answer`, `instruction`, `interrupt`, `stop`, `history`, `output`, `list`, `resultHistory` | 24 h                           | 24 h    | no               |
| `start`                                                                                    | the host's start validity      | 10 min  | yes, at the host |

The skew tolerance defaults to 2 minutes and is configurable when the host store is first created. It is persisted with the
store and cannot change during that store's lifetime, even after replay-protection data has been pruned.

## Commands (controller to host)

| Type            | Body                                                                    | Effect                                                                                                                                                           |
| --------------- | ----------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start`         | `project` (identity, research R9), `agent`, `prompt`, `worktree` (bool) | Starts a session if the project is known and the limit is not reached. A `path` or command-line field refuses as `startFieldNotAllowed`; it is never interpreted |
| `list`          | `after` (cursor, optional), `limit`                                     | One bounded page of all retained sessions, including ended ones, and their last sequence numbers, with `nextCursor` or null                                      |
| `resultHistory` | `after` (last contiguous result seq), `limit`                           | One bounded page of retained result bodies above `after`, with original seqs and `nextAfter` or null                                                             |
| `answer`        | `requestId`, `text`                                                     | Answers an open request of the session                                                                                                                           |
| `instruction`   | `text`                                                                  | Passes text to the agent                                                                                                                                         |
| `interrupt`     | `{}`                                                                    | Interrupts the current step; open requests close with `interrupted`                                                                                              |
| `stop`          | `{}`                                                                    | Ends the agent; the session ends `done` with reason `stopped`                                                                                                    |
| `history`       | `after` (seq), `limit`                                                  | The events of the session with a sequence number above `after`                                                                                                   |
| `output`        | `outputId`, `offset`, `length`                                          | One chunk (at most `OUTPUT_CHUNK_BYTES`) of a stored output                                                                                                      |

## Results (host to controller, control stream)

Every command gets one `result` (sent on the control stream even for a session command):

```text
result.body = { of: <nonce of the command>, outcome: "accepted" | "refused", reason?: Reason, data?: object }
```

`data` carries the new session id for `start`; `sessions` plus `nextCursor` for `list`; `results` plus `nextAfter` for
`resultHistory`; `events` and `latest` (the number of the session's last event, so that a controller sees whether more follow) for `history`; the bytes (base64) for `output`. `limit` is 1 through `MAX_PAGE_ITEMS` for `list` and 2 through `MAX_PAGE_ITEMS` for `resultHistory`; the host may return
fewer entries to keep each page within `MAX_EVENT_BYTES`. `list` cursors follow stable `(createdAt, id)` order. A `history` result is a fresh control-stream
envelope; its event bodies retain their original session sequence numbers, and no expired event envelope is replayed. A
message of an unknown `type` gets no result; it is logged and ignored. If the store cannot commit a result, the host logs the
refusal locally and delays its response until it can safely allocate and persist the recipient's next result sequence; it
never sends an uncommitted sequence number.

### Reasons

`malformed`, `clockSkew`, `expired`, `validityTooLong`, `replay`, `unknownSession`, `rangeBeyondLatest`, `notOpen`, `alreadyAnswered`,
`notAllowed` (sender not accepted), `unknownProject`, `startFieldNotAllowed`, `storeUnavailable`, `limitReached`.

## Events (host to controller, session stream)

The tables of [data-model.md](../data-model.md) ("Events of a session") are the bodies: `created` (seq 1), `state`, `step`,
`request`, `answered`, `closed`.

## Rules the tests pin down

1. A command from a sender with a used nonce is refused `replay`, also after the host restarted; another sender may use the
   same nonce without colliding.
2. A valid answer to an open request is accepted once; a second is `alreadyAnswered`; one for a closed request is `notOpen`;
   one that names another session's request id is `notOpen`.
3. A `start` older than the start validity is `expired`; the same wish with new time and nonce is accepted.
4. A `start` whose own validity is longer than the start validity is `validityTooLong`.
5. A command from a sender not on the host's list is `notAllowed` and is in the log.
6. A `history` after N returns exactly the events above N, in order, however long the controller was away; if N is greater
   than the latest sequence, it is refused as `rangeBeyondLatest`.
7. A step whose result is longer than the cap carries a shortened text with `truncated: true` and an `outputId`; `output`
   chunks reassemble to the stored bytes.
8. No event or sealed message exceeds the limits of `protocol/limits.rs`.
