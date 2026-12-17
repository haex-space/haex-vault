# Data model: WebSocket and loopback targets

No table changes and no migration. A permission is still one row (`kind`, `action`, `target`, `status`,
`vault_device_uuid`); what is new is how the row's text is read and where a grant holds.

## AddressClass (pure, `net_class`)

`Loopback | LocalNetwork | Public`, the class of one IP address (plan R3). `of_ip(IpAddr) -> AddressClass`.
`of_host_name(&str) -> Option<AddressClass>` answers `Some(Loopback)` for `localhost`, `localhost.` and `*.localhost`,
else `None` (the address decides).

## Target text of the `web` kind (extension of the existing grammar)

```text
target      = "*"                                  ; Any, class Public (never loopback or local network)
            | domain                               ; "example.org" or "*.example.org", class Public
            | [class "+"] scheme "://" host [":" port] path ["*"]
class       = "loopback" | "lan"
scheme      = "http" | "https"                     ; ws and wss are matched as http and https
port        = 1-65535 | "*"                        ; "*" only when the class is not Public
```

- The class of a URL target is: the marker if present; else the class of an IP-literal host; else `Loopback` for
  `localhost`/`*.localhost`; else `Public`.
- A marker that contradicts a literal host (`lan+http://127.0.0.1/`) is not understood and the row is absent
  (FR-022 of spec 017, unchanged).
- `loopback+` and `lan+` on a name mean: "this name, when it resolves to an address of that class".
- `:*` means every port of that host (the "all ports" form); the dialog warns more strongly.

`Target::Url(UrlPattern { scheme, host, port: PortPattern, path, path_prefix, class })`, with
`PortPattern { Default, Exact(u16), Any }`.

## Request side

`WebRequest { scheme, host, port, path }` is unchanged. A new `RequestClass` is *not* stored on it: the class of a
request is the class of the address the host would connect to, known only after resolution, so the address check
passes it next to the request: `decide(grants, device, action, &request, class)`.

`Permission::applies_to` for `web`: `grant.class == class && host/port/path match`, with `Public` grants unable to
cover a non-`Public` class (R4).

## Scope (R5)

| Kind | Target | Holds |
|------|--------|-------|
| `shell` | any | this device |
| `web` | class `Loopback` or `LocalNetwork` | this device |
| `web` | class `Public`, `*`, domain | every own device |
| every other | any | every own device |

`scope_for(kind, target_text, device) -> Uuid` replaces `scope_on(kind, device)`.

## Actions

`Action::Connect` (exists, spec 057) gains `(K::Web, "connect")` in `Action::parse`. `Action::covers`:
`AnyMethod` covers `Method(_)` only, so `*` never covers `Connect` (FR-002); `Connect` covers only itself.

## Host listeners (`host_listeners`)

`OwnPorts`: a process-wide set of `u16`, filled by `bind_tcp`, emptied by the guard's drop. `is_own_port(u16)`.

## SocketConnection (`extensions/sockets`)

| Field | Meaning |
|-------|---------|
| `handle` | opaque, random, unique per connection |
| `extension_id`, `frame` | the owner; a call from another frame finds nothing |
| `requested` | the address as the extension gave it (for the dialog and logs) |
| `connected` | the address checked and connected to |
| `subprotocol` | what the server chose, if anything |
| `flow` | the shared `Flow` for this connection: unacknowledged messages and bytes |
| `outgoing` | bounded channel of 32 messages to the writer task |
| `cancel` | `CancellationToken`, ended by R8's hooks |
| `state` | `Opening -> Open -> Closing -> Closed`; only forward |

Limits (constants in `sockets/limits.rs`): 8 per extension, 64 per host, 256 KiB per message, 32 queued sends, window 32
messages and 4 MiB, handshake 30 s (the extension's run time if lower), close wait 2 s.

State transitions:

```text
Opening --handshake ok--> Open --server or extension close--> Closing --close frame answered or 2 s--> Closed
Opening --refused, timeout, limit--> Closed
Open --frame/extension/permission/vault ends--> Closing --> Closed
```

## Events (one frame)

| Type | Data |
|------|------|
| `web:socket-message` | `{handle, kind: "text"\|"binary", data}`; binary is base64 |
| `web:socket-close` | `{handle, code, reason}` |
| `web:socket-error` | `{handle, reason}`; `reason` is the class of FR-021, no address |
