# Contract: wire change (protocol 3)

`sync/change.rs` `Change`, the unit a sync page and a link snapshot page carry. Protocol version 3 (`sync/wire.rs`)
adds two fields; a peer on protocol 2 is refused by the handshake's schema check, as for any version mismatch.

| Field          | Since | Content                                                                                        |
| -------------- | ----- | ---------------------------------------------------------------------------------------------- |
| `sig`          | 3     | The column signature as the crate ships it (`ColumnChange::sig`), a hex string; required.      |
| `delivered_at` | 3     | `ColumnChange::delivered_at`: the HLC under which the sender ships the change again; optional. |

`device_id` stays derived from the HLC on receipt. Pages are ordered, filtered and cut by `ColumnChange::delivery_hlc()`
(`delivered_at` when set, the change's HLC otherwise), not by the HLC alone; the receiver's check that HLCs ascend per
origin uses the delivery HLC.
