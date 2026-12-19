# Contract: bridge calls and events for a WebSocket

Goes into `specs/017-extension-host/contracts/bridge.md` (methods table and events table) at delivery D. The
allowlist (`bridge/allowlist/sockets.rs`) and the table must be identical (the existing contract test). All four calls are
in `NOT_FOR_BACKENDS` and are therefore not listed in `bridge-backend.md`'s allowed set (spec 110 FR-020).

## Methods

| Method                       | Permission                                                      | Params                                                     | Answer               |
| ---------------------------- | --------------------------------------------------------------- | ---------------------------------------------------------- | -------------------- |
| `extension_web_socket_open`  | `web` / `connect` on the address, and the class grant of FR-012 | `{url, protocols?: string[], headers?: {name: value}}`     | `{handle, protocol}` |
| `extension_web_socket_send`  | none (the handle is the proof)                                  | `{handle, kind: "text"\|"binary", data}`; binary as base64 | `{}`                 |
| `extension_web_socket_ack`   | none                                                            | `{handle, count}`                                          | `{}`                 |
| `extension_web_socket_close` | none                                                            | `{handle, code?: 1000\|3000-4999, reason?: string}`        | `{}`                 |

- `url` is `ws://` or `wss://`. Another scheme: 3001. The permission is looked up as `http`/`https` for the same
  address (plan R4). An address in the loopback or local-network class needs a grant of that class; the question then
  names the class (`details.addressClass`).
- `headers`: `parse_headers` of `web.rs`; the fixed list gains `origin`, `sec-websocket-key`, `sec-websocket-version`,
  `sec-websocket-protocol`, `sec-websocket-extensions`. A fixed header: 3001.
- `protocols`: at most 16 tokens of at most 64 bytes each; a token must be a valid `Sec-WebSocket-Protocol` token.
- `send`: data over 256 KiB (decoded): 7000. Full queue (32): 7000. A handle that is not this frame's or is closed:
  the answer of a missing handle (not found), the same for both.
- `ack`: `count` over what was sent is cut to what was sent; the host stops reading at 32 unacknowledged messages or 4 MiB
  and waits for the acknowledgement (the shell's "never acknowledged" and 2 s stall relaxations do not apply to a
  connection, so the bound holds; a caller that does not use the SDK must acknowledge). With a full window and no
  acknowledgement for 60 s the host closes the connection (FR-022). 8000 from a host that does not know it.
- `close`: idempotent; a second call on a closed handle is not found.

### Errors

| Code | When                                                                                             | `details`                                                             |
| ---- | ------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| 1004 | no grant for the address and action                                                              | `{resourceType: "web", action: "connect", target, addressClass?}`     |
| 1002 | denied                                                                                           | same                                                                  |
| 2005 | handshake failed, timed out                                                                      | `{reason: "handshake_failed" \| "timed_out"}`                         |
| 1002 | the address is refused whatever the grants (a class no grant covers, a port the host listens on) | `{resourceType: "web", action: "connect", reason: "refused_address"}` |
| 7000 | limit: connections (8 per extension, 64 per host), queue, message size, handshake time           | `{reason: "limit"}`                                                   |
| 3001 | invalid input                                                                                    | none                                                                  |
| 8000 | not supported (host without this feature; backend)                                               | none                                                                  |

A refused address of the loopback or local-network class and a refused own port of the host (FR-015) answer with the
same `refused_address` and the same text. The answer is the one `fetch` gives (`web_address`), so a name that
resolves to a refused address is refused alike by both.

## Events

Sent to the owning frame only (`emit_to_frame`), counted before they go out (plan R6).

| Type                 | Data                                     | Notes                                                                                                                                                                                                                                                                         |
| -------------------- | ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `web:socket-message` | `{handle, kind: "text"\|"binary", data}` | flow-controlled by `ack`                                                                                                                                                                                                                                                      |
| `web:socket-close`   | `{handle, code, reason}`                 | last event of a handle; `1006` when the connection dropped or the peer never answered a close, `1005` for a close frame without a code, `1001` `idle` (FR-022)                                                                                                                |
| `web:socket-error`   | `{handle, reason}`                       | `reason` is `limit` (received message over the size: the host closes with 1009), `handshake_failed` after open (a protocol error, followed by the close), `timed_out` (no acknowledgement for 60 s, FR-022, or a silent peer, FR-023, followed by the close); no address text |

No event reaches a frame after the end of its connection (FR-010).
