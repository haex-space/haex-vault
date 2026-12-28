# Contract: wire protocol

Frames are those of the sync protocol (`u32 BE length ‖ postcard`), with the limits of `haex-link/1`: 64 KiB until
both proofs checked out, 4 MiB after.

## `haex-link/1` (first exchange, as changed by spec 106)

Same as `haex-link/1` (spec 024 `contracts/sync-protocol.md`) with two changes, made in place because there is no
installed version to stay compatible with (research R5). First, after the accepted `Decision`, the host sends

```text
H → N: Plan { total: u64, link_id: [u8; 32] }
```

The `link_id` is new in `Plan`. The new device stores its resume record (data-model.md) on receiving it. Everything
else (`Hello`, `Proof`, `HostProof`, `Decision`, `Page`, `Transfer`, `Done`, `Abort`) is unchanged.

**Acknowledgement** (spec FR-019, SC-007, research R12): after it has stored a page, the new device sends one or
more progress acknowledgements:

```text
N → H: Applied { done: u64, page_done: bool }
H → N: AppliedAck { done: u64 }   // confirms that the main device has shown this value
```

`done` counts bytes stored since the start of **this connection's** plan, in the size the pages are filled by. Each
value advances by at most one page. If storing a page releases previously held groups, the new device reports the
stored bytes in one-page steps and waits for the matching `AppliedAck` before sending the next step. The final value
for a page has `page_done: true`; the host waits for it before sending the next page. If the page stores no additional
bytes, it still sends an `Applied` with the unchanged `done` and `page_done: true`. This keeps the two devices within
one page even when held groups become available together. A continued transfer reports what it stored in this
connection; the main device adds the part before it (data-model.md, `plan_total`). `Applied` and `AppliedAck` are
appended to `LinkMessage`; resume variants follow in a later PR. The main device shows each acknowledged `done` as
progress. A value above the announced total, smaller than a previous one, or advancing by more than one page ends the
link as a protocol error.

## `haex-link-resume/2` (continue)

The new device dials the main device's endpoint. The main device accepts on its node's router (like `haex-sync/1`).

```text
N → H: ResumeHello { link_id, nonce_n: [u8; 32], vector: Vector, schema: SchemaVersion, mac_n: [u8; 32] }
H → N: ResumeAccept { nonce_h: [u8; 32], total_remaining: u64, schema: SchemaVersion, mac_h: [u8; 32] }
H → N: Page ... Page, Transfer { ... }   (as in the first exchange)
N → H: Done { link_id }
```

`ResumeHello` and `ResumeAccept` are appended `LinkMessage` variants. The unused `LinkMessage::Resume` (H → N) stays
where it is so the indices of the variants after it do not move; it is documented as superseded.

**MACs**: under the session secret of the first exchange, in the signing domain `Domain::LinkResume`
(`haex-link-resume/v1`):

- `mac_n = MAC(secret, "N" ‖ link_id ‖ nonce_n ‖ endpoint_n ‖ endpoint_h ‖ hash(vector) ‖ schema)`
- `mac_h = MAC(secret, "H" ‖ link_id ‖ nonce_n ‖ nonce_h ‖ endpoint_n ‖ endpoint_h ‖ total_remaining ‖ schema)`

The two roles are separated by the leading letter, so neither message can be replayed as the other; `nonce_n` and
`nonce_h` are fresh per attempt, so a recorded `ResumeHello` does not work again. The main device also requires that
`endpoint_n` is the endpoint of the device the record names.

Both devices compare the authenticated `schema` with their own before exchanging pages. A mismatch ends the
continuation before transfer, just as an ordinary sync handshake refuses incompatible devices. Version 2 uses a new
ALPN so an older implementation cannot accept a continuation without this check.

**Refusal**: the main device closes the connection **without any message** when: the link id is unknown, the record is
not `transferring`, it is older than the retention time, the MAC does not check, the endpoint does not match, or the
vector is malformed. All of these are one outcome; the new device counts it as a refusal (research R8). The handler
spends no more than the MAC check on a request that fails it, and handles at most one resume per link at a time. A
second one that proves itself while the first runs is not a refusal: it is closed with the throttle's close code 2,
which the new device retries without counting. Resumes of different links run side by side.

**Frames**: `ResumeHello` is read with the 64 KiB handshake limit; `vector` is bounded by the number of origins and the
limit rejects an oversized one.

## Timeouts

`FRAME_TIMEOUT` of 20 s on every read after the proofs, on both sides: the connection counts as lost and the link as
paused (research R8).
