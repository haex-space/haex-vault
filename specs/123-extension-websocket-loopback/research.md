# Research: WebSocket and loopback targets for the `web` permission

Decisions that the plan rests on, each with what it was weighed against. Findings from the code are at `main`,
`d31282ea6`. "R" numbers are referenced from `plan.md`, `tasks.md` and the contracts.

## R1. The connection is opened by the host over a stream it opened itself

**Decision**: open the TCP connection with `tokio::net::TcpStream::connect(vetted_addr)`, wrap it in TLS for `wss`
(the configuration of `extensions/mail/connect.rs`: rustls with `ring` and `rustls-platform-verifier`), then hand the
stream to `tokio_tungstenite::client_async_with_config` with the request the host built (extension headers minus
`FIXED_HEADERS`, sub-protocols).

**Why**: only this path lets the host connect to exactly the address it classified (FR-013). `connect_async` would
resolve the name again. `tokio-tungstenite` is already in the tree with the `handshake` feature, which has
`client_async`; `tokio-rustls` and the platform verifier are in the tree for mail. No new dependency, no second TLS
stack, the same certificate rules as mail and HTTP (no override for an extension).

**Alternatives**: `reqwest` with an upgrade (no WebSocket support in reqwest 0.13 without an extra crate);
`connect_async` with a custom connector (resolves by itself); the `nostr-sdk` socket (owns its own connections).

## R2. HTTP and WebSocket resolve names in one place, and connect to what was checked

**Decision**: a module `extensions/web_address.rs` resolves a name with `tokio::net::lookup_host` (behind a small
`AddressResolver` trait so tests inject answers), classifies every address with `net_class::AddressClass::of_ip`
(R3), keeps only the addresses of the classes the request's grants cover (R4) and fails when none is left. For HTTP
it then builds (and caches, R2b) a `reqwest::Client` with `resolve_to_addrs(host, &kept)`; for WebSocket it connects
to the first reachable kept address (R1). An IP literal skips resolution and is classified directly. The check runs
for the first request and for every redirect target, in the existing redirect loop.

**Order**: the grant check on the name comes first (host, port, path and action, any class). A name that no grant
covers is never resolved: the question (1004) is raised before any lookup, because a lookup of an extension-chosen name
tells the name's owner (a DNS channel). Only a name some grant covers is resolved, and then each address is classified.

**No proxy**: the pinned client is built with `.no_proxy()`, as `remote_storage/http.rs:43-48` does. `resolve_to_addrs`
does not govern a proxied request: the proxy would resolve the name again and could reach another address. (The shared
client of today, `web.rs:61`, has no `no_proxy()`; the per-address client replaces it for every request, so the change
closes that gap for plain HTTP too.) The WebSocket path opens its own `TcpStream` and never uses a proxy.

**R2b: client cache.** A `reqwest::Client` is built per distinct `(host, kept addresses)` and held in a bounded map
(64 entries, 60 s idle), so repeated requests to one host keep their connection pool, as today. The key contains the
addresses only, never the extension: two extensions that reach the same host with the same addresses share a
connection, exactly as the one shared client does now.

**Why not a custom `reqwest::dns::Resolve` on the shared client**: it cannot know which grants the request holds. A
`task_local` would carry them, but `hyper-util` may poll or spawn the connect outside the request's task, and a
failure there would silently use another request's answer. The per-address client has no such state.

**Why not check, then let reqwest resolve again**: a second answer (DNS rebinding) is the very case the spec closes
(US3 scenario 3).

**Alternatives**: a custom `Resolve` with a global map (cross-extension leak, see above); connecting to the literal
address with a `Host` header (breaks TLS server name checks).

## R3. One classifier, extracted from `model_jobs/place.rs`

**Decision**: a pure module `net_class` with `AddressClass { Loopback, LocalNetwork, Public }` and
`AddressClass::of_ip(IpAddr)`.

- Loopback: `127.0.0.0/8`, `::1`, unspecified (`0.0.0.0/8`, `::`, because a connect to them reaches this device).
- Local network: `10/8`, `172.16/12`, `192.168/16`, `169.254/16`, `100.64/10`, `fc00::/7`, `fe80::/10`, `fec0::/10`
  (deprecated site-local, still routed inside some networks).
- Public: everything else.
- Embedded IPv4: the mapped form `::ffff:a.b.c.d` is the IPv4 address it carries (the kernel delivers it as that
  address; it is in `place.rs`). The **translated** forms, the deprecated IPv4-compatible form and NAT64
  `64:ff9b::/96` (`remote_storage/address.rs:60`), are classified by the IPv4 address they carry **except** that an
  embedded loopback or unspecified address is `LocalNetwork`: a NAT64 packet is routed to a gateway and the translation
  happens off this device, so `64:ff9b::7f00:1` is not "a program on this computer" (and a loopback grant must not be
  what it takes to reach it). An embedded private address is `LocalNetwork`, an embedded public one `Public`.
- Name rules: `localhost`, a trailing dot, and any `*.localhost` are loopback by name (RFC 6761) and are **not sent to
  a resolver**: the host connects to `127.0.0.1` or `::1` itself, because not every resolver keeps to the RFC and a
  public answer for a `.localhost` name must never decide the class. Every other name is classified only by the address
  it resolves to (spec FR-011).
- Notations: `Url::parse` already turns `127.1`, `2130706433` and `0x7f.0.0.1` into `127.0.0.1` for a special
  scheme, and `ws`/`wss` count as special; the tests pin that (US3 scenario 5) so a change of the `url` crate cannot
  reopen it.

**Why**: `model_jobs/place.rs:63` already encodes the three classes the spec needs (this device, own network,
the rest) including the shared space `100.64/10` of carrier NAT and Tailscale. The other classifiers in the tree
(`remote_storage/address.rs`, `sync/connections.rs`, `sync/link/address_classes.rs`, `mail/mod.rs`,
`marketplace/store.rs`, `mcp_server/oauth.rs`) answer other questions (forbidden sets, counts, "plain http is
allowed"), so they stay. `place.rs` is rewired to the shared function (`Loopback` to `ThisDevice`, `LocalNetwork` to `Network`) and keeps its
name heuristics (`of_name`, which deliberately treats `*.localhost` as `Network`) for display. Because a translated
address embedding loopback is `LocalNetwork` above, its result changes only for an address that embeds a private or
loopback IPv4 in NAT64 or compatible form (`Cloud` before, `Network` now): stricter, never looser. In particular
`64:ff9b::7f00:1` is never `ThisDevice`, which is the one place that skips consent.

**Deferred**: converging the other classifiers into `net_class` (one implementation per rule) is a follow-up, not part
of this feature.

## R4. A class grant is a marker in the stored target text; no new column

**Decision**: a `web` target can carry the class it is for as a prefix of its scheme: `loopback+http://x/*`,
`lan+https://nas.local:8080/*`. The prefix is implicit for IP literals and `localhost` (their class is their own),
and optional there. `Target::Url` gets a `class` field; `Target::Domain` and `Target::Any` are always `Public`.

Matching (`Permission::applies_to` for `web`): a request has a class, the class of the address the host would connect
to (R2). A grant covers it only if the grant's class equals the request's class and the host, port and path match as
today, except that the three loopback hosts `127.0.0.1`, `localhost` and `[::1]` compare equal to each other (one
set, FR-012; the existing exact host match of `permissions/target.rs:268-279` would otherwise make a `127.0.0.1` grant
miss `localhost`). Scheme, port and path are still compared.

**Grammar**: a bracketed IPv6 host (`http://[::1]:3791/*`) with an optional port is parsed for URL targets;
`parse_url_pattern` splits at the last colon and `valid_host` accepts labels of `a-z0-9-` only today, so both change
(tasks T010). A grant with no marker (every grant stored before this feature) is `Public` unless its host is a literal or
`localhost`, so a domain or `*` grant never covers a resolved loopback or local-network address (FR-014), stored
grants included, with no migration.

**Ports**: `UrlPattern.port` becomes `PortPattern { Default, Exact(u16), Any }`; `:*` is accepted only on a target
whose class is not `Public` (FR-012 "all ports").

**Why**: the permission table, its natural-key id and the settings write path all keep one `target` string, and the
manifest bundle crate validates only that `permissions` is an object (`haex-bundle verify.rs:266`), so no vault-sdk
release is needed for the manifest. A column would need a migration and a change of the permission id.

**Alternatives**: a `class` column (migration, id change, CRDT schema); a separate permission kind (duplicates
`web`'s target forms and the 1004 flow).

## R5. Device scope follows the target, not only the kind

**Decision**: replace the kind-only `is_device_scoped`/`scope_on`/`fits` by `scope_for(kind, target_text, device)`
and `fits_target(kind, target_text, vault_device_uuid)`; `web` with a non-`Public` class is device-scoped, `shell`
stays device-scoped, every other kind stays vault-wide. `candidates()` already drops a vault-wide _allow_ of a
device-scoped kind, and now does so per target, so a vault-wide allow of `http://127.0.0.1:9000/*` written before
this feature counts nowhere and every device asks again (the rule the old vault-wide shell rows follow).

**Call sites** (all in `extensions/`): `commands/permissions.rs:60,79,190`, `bridge/permissions.rs:154` (the question's
`deviceScoped`), `permissions/store.rs:109`, `registry/declared_view.rs:19` and its install test.

**Why**: the class is a property of the target, and the scope must be decided where the target text is known.

## R6. Flow control: the shell's `Flow`, moved, with an async wait and a byte window

**Decision**: move `shell/flow.rs` to `extensions/flow.rs` (`pub(crate)`, same behaviour for the shell), add
`wait_for_room_async` (a `tokio::sync::Notify` where the shell's `Flow` has a `Condvar`) and a byte count beside the
message count. A connection's window is **32 unacknowledged messages and 4 MiB**, whichever is reached first; the
shell passes no bytes and is unchanged. `forget` on a reloaded page is inherited. The shell's two
relaxations are **not** inherited for a connection: "a frame that never acknowledged is not waited for" and the 2 s
stall rule both let output past the window, which would break the bound of SC-004. `Flow` gets a strict mode (the shell
keeps its relaxations): the reader waits until the frame acknowledges, however long. Nothing else is held up by that
wait (the writer is a separate task), and the connection ends with its frame. An SDK always acknowledges (the socket API
is new, so no older SDK exists); a caller that uses the bridge without the SDK and does not acknowledge gets 32
messages and then a quiet connection, which the contract says.

**Message size**: 256 KiB per message in either direction (the spec's 1 MiB default is lowered; see the spec's
Assumptions). A binary message is base64-coded on the bridge, a third larger, and 32 of them in flight stay under
the 4 MiB window anyway. Per extension the worst case is 8 connections x 4 MiB = 32 MiB.

**Receive path**: the reader task waits for room, then reads the next message (so TCP slows the server), counts it
(`sent`), then emits it. **Send path**: a bounded channel of 32 messages per connection feeds a writer task; a full
channel fails the call with 7000, never grows.

**Why**: the shell's flow is the same problem with the same failure modes (an SDK from before the ack, a frame still
loading, a page that loaded anew); one implementation per rule.

## R7. Events go to the owning frame only

**Decision**: add `emit_to_frame(emitter, host, extension_id, frame, type, data)` beside `emit_to_frames`. A connection
stores its frame id; every method that names a handle compares the caller's frame with it and answers a missing
handle for any other (FR-009), exactly as `shell` answers 1001/not found for a foreign session.

## R8. Lifetime hooks sit beside the shell's

**Decision**: a `SocketState` held in `ExtensionHost` next to `shells` (`host.rs:118`) with
`end_frame(frame)`, `end_extension(extension_id)`, `end_revoked(db, device)` and `end_all()`; a connection is a task
with a `CancellationToken`, ended with a close frame and a bounded wait. The registry entry exists from the start of the
handshake (state `Opening`, owner, token), so an `end_*` call cancels a pending open; before `open` answers, the host
re-evaluates the grant and the frame's ownership and closes the socket instead of returning a handle if either is gone. Call sites, each beside the matching shell or
watch call: `commands/frames.rs` (frame closed: that frame's connections, not only the last frame's; frame reloaded:
that frame's connections), `commands/manage.rs:74,123` and `registry/lifecycle.rs:148` (disable, remove, unload),
`commands/permissions.rs` (`end_revoked_watches` pattern: a withdrawn `connect` grant), `host.rs:206` (the vault's
close). Connections are not registered with `vault_gate::ChildRegistry`: that registry kills child processes, and a
connection is a task.

## R9. The host's own listeners go through one binding function

**Decision**: `host_listeners::bind_tcp(addr)` binds, records the bound port in a process-wide set and removes it when
the returned guard is dropped. The four sites that bind a TCP listener on loopback call it: `browser_bridge/server.rs:73,86`,
`files/media/server.rs:52`, `mcp_server/http.rs:49,52` (and `platform_probe.rs:122`, a probe). `is_own(class, port)` answers
FR-015: for a loopback-class address it matches the port **ignoring which loopback address** (`127.0.0.2:P` and
`[::1]:P` are refused when the host listens on `P`); for a local-network address it matches when the recorded listener
was bound to a non-loopback address (an unspecified bind such as `0.0.0.0` counts), so a future service that listens
on the network is covered too, with no false refusals for a device that merely uses the same port number. A script `scripts/check-host-listeners.ts` (the repo's `check-*.ts` convention) fails CI on a
`TcpListener::bind` outside the module, so a service added later cannot forget to join.

**Checked**: the agent browser uses `--remote-debugging-pipe` (`agent_browser/process.rs:39`), so it opens no
TCP port. UDP sockets (iroh) are out: the `web` kind is TCP.

**Alternatives**: reading the process's open sockets from the OS (Linux `/proc/net/tcp`, macOS `libproc`, Windows
`GetExtendedTcpTable`). Rejected: three code paths, and Android 10+ hides `/proc/net/tcp` from apps, so it fails on a
platform the spec names.

## R10. Handshake details

- **Redirects**: a `3xx` handshake answer arrives as `tungstenite::Error::Http(response)`; the host reads `Location`,
  builds the next address, and repeats the check of R2 and the grant check for `connect`, at most `MAX_REDIRECTS`
  times, dropping `Authorization`, `Cookie`, `Proxy-Authorization` when the origin changes (as `web.rs` does).
- **Headers**: `parse_headers` and `FIXED_HEADERS` are reused (made `pub(crate)`); `Origin` is added to the fixed
  list for sockets and the host sends none (spec Assumptions).
- **Sub-protocols**: the extension offers a list; the server's choice comes back in the open answer; a choice that was
  not offered fails the handshake.
- **Ping**: `tungstenite` answers pings automatically when the stream is read. The host also pings every 30 s and
  closes a connection from which nothing came for 60 s (FR-023), and a full window nobody acknowledges for 60 s
  (FR-022); the times are `limits::Timing`, shortened in tests. The 60 s run only while the host reads.
- **Close**: the host sends a close frame with the extension's code and reason and waits at most 2 s for the answer.
- **Certificates**: no override, the verifier of mail and HTTP.

**Open (to measure, not decide here)**: whether T3 Code's server accepts a handshake with no `Origin`. It issues a
WebSocket ticket over HTTP (`/api/auth/websocket-ticket`) and answers CORS with `*`, which suggests it does. Quickstart M2
checks it against a real server and, if it refuses, adds an `origin` option under the class and
`connect` rules (spec Assumptions).

## R11. Backends do not get the calls

**Decision**: the four method names are added to `NOT_FOR_BACKENDS` (`bridge/backend_methods.rs:26`) with a test, the
contract table of spec 110 gets the row, and `bridge-backend.md` §2's checklist question 4 ("does it start something
that outlives the call?") is answered there. HTTP from a backend is unchanged except that the new address check applies
to it, because it goes through the same `web` code.

## R12. Errors

Existing codes only: 1002 denied, 1004 prompt required (with `{resourceType: "web", action: "connect", target}`),
3001 invalid input, 7000 limit (also a full send queue and a message over the size), 8000 not supported, `Web` for
handshake, refused address and timeout. The reason class of FR-021 is in `details.reason`:
`denied | refused_address | handshake_failed | timed_out | limit`. A refused own port and a refused class answer with
the same `refused_address` and the same text, so the answer does not say which service listens there.

## R13. The extension SDK

`vault-sdk` gets `client.web.socket.open(url, {protocols?, headers?})` returning a socket object with `send`,
`close`, `onMessage`, `onClose`, `onError` and `supported`. It acknowledges each message after the listeners ran, in
one `extension_web_socket_ack` per socket per tick, exactly as `src/api/shell.ts:53-90` does for `shell:output`, and
falls back to no acknowledging when the host answers 8000 to `ack`.

**Early events**: the host sends the answer of `open` before its reader task emits anything, and a window of 32
messages is all it can have out. The SDK installs one dispatcher for `web:socket-*` events before the first `open`;
events for a handle it does not know yet are held (bounded by the window plus one terminal event) and handed over when
`open` resolves, and messages that arrive before the extension's first `onMessage`/`onClose` are held the same way and
delivered when it registers. An acknowledgement follows delivery, never the receipt, so the host's window also covers
what the SDK holds. A host without the feature answers 8000 to
`open`, which the SDK maps to `supported === false`. Separate repository, separate release; the host does not pin
the TypeScript SDK (extensions bundle it), only `haex-bundle` (unchanged).

## R14. Tests and where they run

- Rust unit tests for `net_class`, the target grammar, scope, `candidates`, the address check with an injected
  resolver (names that resolve to loopback, a changing answer, IPv4-mapped, NAT64, notations).
- Integration tests with a local `tokio-tungstenite` server (flood, slow reader, size limit, redirect, close codes,
  sub-protocols) on the bridge fixture used by `shell_flow_tests.rs`.
- The bridge contract tests: every new method in `bridge.md`, every new method in `all_methods()`, and in
  `NOT_FOR_BACKENDS`.
- Tests name what they saw (status of the handshake, address class, close code, unacknowledged count), per the repo's
  rule that CI failures be readable without a rerun.
- Windows logic (class parse, no OS calls) is testable on Linux; no `cfg` in the new modules.
- E2E (the `haex-e2e-tests` rig) is not needed for the host; one scenario is listed in the quickstart for the first
  real consumer and is not a gate.
