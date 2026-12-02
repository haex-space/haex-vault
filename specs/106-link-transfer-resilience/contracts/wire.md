# Contract: wire protocol

Frames are those of the sync protocol (`u32 BE length ‖ postcard`), with the limits of `haex-link/1`: 64 KiB until
both proofs checked out, 4 MiB after.

## `haex-link/2` (first exchange)

Same as `haex-link/1` (spec 024 `contracts/sync-protocol.md`) with two changes. First, after the accepted `Decision`, the
host sends

```text
H → N: PlanV2 { total: u64, link_id: [u8; 32] }
```

instead of `Plan { total }`. `PlanV2` is a variant appended to `LinkMessage` (index after `Plan`). The new device stores
its resume record (data-model.md) on receiving it. Everything else (`Hello`, `Proof`, `HostProof`, `Decision`, `Page`,
`Transfer`, `Done`, `Abort`) is unchanged.

**Acknowledgement** (spec FR-019, research R12): after it has stored a page, the new device sends

```text
N → H: Applied { done: u64 }   // bytes stored since this connection's plan, in the size the pages are filled by
```

after every stored page (a page is a few MB at most and the frame a few bytes, so there is nothing to throttle, and
the two devices stay within one page of each other). `done` counts from the start of **this connection's** plan, so a
continued transfer reports what it stored in this connection; the main device adds the part before it (data-model.md,
`plan_total`). `Applied` and `PlanV2` are the variants appended to `LinkMessage` by PR A2 (`Applied` first, then
`PlanV2`); the resume variants follow in a later PR. The main device reads these while it writes pages, shows the last `done` as its
progress, and treats any other message as the next step (the `Done` after `Transfer`). It never shows more than the last
`Applied`. A value above the announced total, or smaller than a previous one, ends the link as a protocol error.

Second, the acknowledgement above.

**Negotiation**: the new device's endpoint lists `haex-link/2` and `haex-link/1`; the host dials `/2` first and `/1`
when the ALPN is refused. A `/1` link works as before and cannot continue after a break.

## `haex-link-resume/1` (continue)

The new device dials the main device's endpoint. The main device accepts on its node's router (like `haex-sync/1`).

```text
N → H: ResumeHello { link_id, nonce_n: [u8; 32], vector: Vector, mac_n: [u8; 32] }
H → N: ResumeAccept { nonce_h: [u8; 32], total_remaining: u64, mac_h: [u8; 32] }
H → N: Page ... Page, Transfer { ... }   (as in the first exchange)
N → H: Done { link_id }
```

`ResumeHello` and `ResumeAccept` are appended `LinkMessage` variants. The unused `LinkMessage::Resume` (H → N) stays
where it is so the indices of the variants after it do not move; it is documented as superseded.

**MACs**: under the session secret of the first exchange, in the signing domain `Domain::LinkResume`
(`haex-link-resume/v1`):

- `mac_n = MAC(secret, "N" ‖ link_id ‖ nonce_n ‖ endpoint_n ‖ endpoint_h ‖ hash(vector))`
- `mac_h = MAC(secret, "H" ‖ link_id ‖ nonce_n ‖ nonce_h ‖ endpoint_n ‖ endpoint_h ‖ total_remaining)`

The two roles are separated by the leading letter, so neither message can be replayed as the other; `nonce_n` and
`nonce_h` are fresh per attempt, so a recorded `ResumeHello` does not work again. The main device also requires that
`endpoint_n` is the endpoint of the device the record names.

**Refusal**: the main device closes the connection **without any message** when: the link id is unknown, the record is
not `transferring`, it is older than the retention time, the MAC does not check, the endpoint does not match, or the
vector is malformed. All of these are one outcome; the new device counts it as a refusal (research R8). The handler
spends no more than the MAC check on a request that fails it, and handles at most one resume per link at a time (a
second one while the first runs is refused).

**Frames**: `ResumeHello` is read with the 64 KiB handshake limit; `vector` is bounded by the number of origins and the
limit rejects an oversized one.

## Timeouts

`FRAME_TIMEOUT` of 20 s on every read after the proofs, on both sides: the connection counts as lost and the link as
paused (research R8).
