# Data Model: Linking shows what it does, and survives a standby

Everything here is device-local (`_no_sync`) or derived. Nothing new synchronizes.

## Stored

### `link_join_resume_no_sync` (new, in the new device's partly filled vault)

One row at most: a vault is filled by one link.

| Column          | Type    | Notes                                                                                                       |
| --------------- | ------- | ----------------------------------------------------------------------------------------------------------- |
| `link_id`       | BLOB 32 | Sent by the main device in `Plan`; names the link on both sides.                                            |
| `host_endpoint` | BLOB 32 | The main device's iroh endpoint id (the remote id of the first connection).                                 |
| `host_addr`     | BLOB    | The main device's last known address (direct addresses and relay URL), postcard of the iroh address.        |
| `resume_secret` | BLOB 32 | Session secret of the first exchange (`LinkCode::session_secret`). Key material: only in this encrypted DB. |
| `total`         | INTEGER | The snapshot's total in the size the pages are filled by, as announced in the first `Plan`.                 |
| `done`          | INTEGER | Bytes of pages successfully stored across all attempts; advanced only after a page is applied.              |
| `started_at`    | INTEGER | Milliseconds since the epoch; the retention time counts from here (research R11).                           |
| `refusals`      | INTEGER | Consecutive refused dials; reset by a connection that gets as far as the proof (research R8).               |
| `servers`       | TEXT    | The servers chosen for the join (`ServerConfig` as JSON); `NULL` in a record of an older version.           |

Written when the first `Plan` arrives, with `done = 0`. Updated after each page is applied. When the
link finishes, delete the resume row and keep the vault. When the link is cancelled, delete the vault and the row with
it.

### `pending_links_no_sync` (existing, on the main device) + `peer_name`, `plan_total`, `plan_done`

Three columns added, all nullable: `peer_name TEXT`, the name the new device gave itself, so a paused link can be shown
and cancelled with a name after a restart (existing rows have `NULL` and show the device's list name as a fallback);
`plan_total INTEGER`, the total of the first plan, and `plan_done INTEGER`, the cumulative bytes sent across attempts.
Both are set when known and updated as pages are sent. On a continued plan, use `done = plan_done` and
`total = max(plan_total, plan_done + total_remaining)`. This preserves completed work and rebases the total upward if
the host's data grew while paused (FR-019). No other change: the row already holds `link_id`, `resume_secret`,
`state`, `created_at`.

### Marker file `<vault>.paused` (new, beside the partly filled vault)

Empty. Replaces `<vault>.pending` while a link is paused so the start-up cleanup keeps the vault; its modification
time is set to the transfer's `started_at`. It is removed when the link finishes (then the vault is kept as always) or
is cancelled (the vault goes). The cleanup removes a `.paused` vault when that timestamp is at least 24 hours old.

## Derived (never stored)

### `ConnectionRegistry` entry and `ConnectionPath`

One in-memory entry per open iroh connection of the app: `(remote id, purpose from the ALPN, ConnectionPath)`, made by
the endpoint hook when the handshake ends and removed when the connection closes (research R1). `ConnectionPath` is
`none`, `local`, `internet` or `relay { host }`, computed from the selected path and updated as it changes. Never
stored, never synchronized.

### Link state, new device (`LinkJoinState`)

```text
searching ──▶ waiting_for_confirmation ──▶ transferring ──▶ done
                      │                        │   ▲
                      ▼                        ▼   │ (resume succeeded)
                   failed                    paused ──▶ failed (cannot continue, FR-013)
                                                │
                                                └──▶ cancelled (vault removed)
```

`waiting_for_confirmation` and `transferring` carry the `remoteId` of the other device, which is the key for the shared
connection info (the path itself is not part of the link state); `paused` carries the progress it stopped at and
`reconnecting: bool` (a retry is running now).

### Link state, main device (`LinkingStage`)

`code_shown`, `awaiting_confirmation`, `transferring`, and new: `paused`. `paused` comes from the database
(`transferring` records with no live connection), so the status of a main device reads paused links of every earlier
session too (research R11). `transferring` and `paused` carry `new_device_name`; `transferring` also carries `remoteId`.

### Progress of a resumed link

At the start of a continued transfer, `done` is the persisted count of successfully stored pages and
`total = max(stored_total, done + remaining)`, where `remaining` is the continued `Plan` total from the main device.
Each newly applied page advances `done` by its size. This keeps `done` nonnegative and monotonic, keeps it at or below
`total`, and increases the announced total when the host's data grew while paused.

## Validation rules

- A resume is accepted only for a `link_id` with a record in state `transferring`, younger than the retention time, and
  a MAC under that record's secret that checks (contracts/wire.md). Every other case ends the connection without an
  answer.
- A vault never leaves the `paused` state except by: a successful resume, cancel, a refusal count of 3 (FR-013), the
  retention time, or a failure that cannot be continued (storage full, schema or protocol mismatch).
- `ConnectionPath::relay.host` is a host name only; the status carries no address and no key.
