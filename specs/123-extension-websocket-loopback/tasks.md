---
description: 'Task list for WebSocket and loopback targets for the web permission'
---

# Tasks: WebSocket and loopback targets for the `web` permission

**Input**: [spec.md](spec.md), [plan.md](plan.md) (with its `## Reuse` and `## UI Building Blocks`),
[research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: included. The repository's rule is that tests carry diagnostics (a failure names what it saw: class,
handshake status, close code, unacknowledged count), and the spec's success criteria are test-shaped.

**Organization**: by user story. The three P1 stories are ordered by dependency, not by number: US3 first (it closes the
loopback hole that exists today and is the base of the others), then US1, then US2's UI. Each delivery letter is a PR of
the stack in `plan.md` §Delivery.

## Format: `- [ ] T### [P?] [US#?] Description with file path`

- **[P]**: different files, no dependency on an unfinished task.
- Paths are relative to the repository root. `src-tauri/src/` is abbreviated `rs/`.
- Cargo through the Nix dev shell, run from `src-tauri/` (the repository root has no `Cargo.toml`; or pass
  `--manifest-path src-tauri/Cargo.toml`), targeted tests only. `cargo test` takes one positional filter: for several
  filters put them after `--` (`cargo test -j 4 -p haex -- net_class place`), or use one invocation each. Before authoring a new
  named function, class or module, query graphify first (`graphify query "<purpose>"`); the Reuse section is the result
  of that for this feature, so a new name that is not in it needs the same check.

---

## Phase 1: Setup

- [x] T001 Add the npm group `check:host-listeners` (`node --test scripts/check-host-listeners.ts`) to `package.json` and a step "Check host listeners" next to "Check extensions" in `.github/workflows/ci.yml:201-203` (same `if: needs.changes.outputs.non_docs == 'true'` guard).

---

## Phase 2: Foundational (PR B, and the grammar half of PR C)

**Purpose**: the classifier, the host's own ports, and the permission grammar that every story uses. Nothing in a story
starts before this phase is green.

**Checkpoint**: `net_class`, `host_listeners` and the class grammar exist with tests; `place.rs` behaves as before; no
behaviour of any bridge method has changed yet.

### Classifier and own listeners (PR B)

- [x] T002 [P] Create `rs/net_class.rs` and add `pub mod net_class;` in `rs/lib.rs`: `AddressClass { Loopback, LocalNetwork, Public }`, `AddressClass::of_ip(IpAddr)` and `of_host_name(&str) -> Option<AddressClass>` as research R3. Loopback: `127.0.0.0/8`, `::1`, unspecified (`0.0.0.0`, `::`). Local network: `10/8`, `172.16/12`, `192.168/16`, `169.254/16`, `100.64/10`, `fc00::/7`, `fe80::/10`, `fec0::/10`. Loopback also covers `0.0.0.0/8`. IPv4 embedded as `::ffff:a.b.c.d` is classified as the IPv4 address it carries; the translated forms (the IPv4-compatible form and NAT64 `64:ff9b::/96`) too, except that an embedded loopback or unspecified address is `LocalNetwork`, never `Loopback` (research R3; reuse the logic of `rs/remote_storage/address.rs:60` and `rs/model_jobs/place.rs:63`, do not copy it: move it). `of_host_name` answers `Some(Loopback)` for `localhost`, `localhost.` and any `*.localhost`, else `None`. No `cfg`, no OS call.
- [x] T003 [P] Create `rs/net_class_tests.rs` (`#[path]` module as the repo does): the edges of every range (`127.0.0.0`, `127.255.255.255`, `100.63.255.255`, `100.64.0.0`, `100.127.255.255`, `100.128.0.0`, `172.15.255.255`, `172.16.0.0`, `172.31.255.255`, `172.32.0.0`, `169.254.0.1`, `fe80::1`, `febf::1`, `fec0::1`, `fc00::1`, `fdff::1`, `fe00::1`), unspecified, `0.0.0.0`, `0.1.2.3`, `::`, the embedded forms (`::ffff:127.0.0.1` is `Loopback`, `::ffff:10.0.0.1` is `LocalNetwork`, `::127.0.0.1` and `64:ff9b::7f00:1` are `LocalNetwork`, `64:ff9b::c0a8:101` is `LocalNetwork`, `64:ff9b::808:808` is `Public`), the classes of `fec0::1` (`LocalNetwork`) and `fe00::1` (`Public`), and the notations through `url::Url::parse` for `ws://127.1/`, `ws://2130706433/`, `ws://0x7f.0.0.1/`, `ws://[::ffff:127.0.0.1]/` (US3 scenario 5), so a change in the `url` crate cannot reopen it. Every assertion message names the input and the class it got.
- [x] T004 Rewire `rs/model_jobs/place.rs`: `of_ip` becomes a mapping of `net_class::AddressClass` to `Place` (`Loopback` to `ThisDevice`, `LocalNetwork` to `Network`, `Public` to `Cloud`); keep `of_name` and `place_of`. Add tests in the file's existing tests that a NAT64 and an IPv4-compatible address embedding a private IPv4 is now `Network` (stricter, recorded in plan Reuse) and that `64:ff9b::7f00:1` and `::127.0.0.1` are `Network`, never `ThisDevice` (`needs_consent` stays true); `::ffff:127.0.0.1` stays `ThisDevice`. Run `cargo test -p haex place`.
- [x] T005 [P] Create `rs/host_listeners.rs` and add `pub mod host_listeners;` in `rs/lib.rs`: `bind_tcp(addr: SocketAddr) -> io::Result<(tokio::net::TcpListener, ListenerGuard)>` (binds, records the bound port in a process-wide set, removes it when the guard drops) and `is_own(class: AddressClass, port: u16) -> bool` (research R9: a loopback-class address matches the port whichever loopback address; a local-network address matches a port whose listener was not bound loopback-only). `bind_tcp` records the port and whether the bind address is loopback.
- [x] T006 [P] Create `rs/host_listeners_tests.rs`: a bound port is own, becomes not own when the guard drops, port `0` records the port the OS chose, v4 and v6 binds of one port count once and drop independently; a loopback-only listener is not own for a local-network address, a `0.0.0.0` listener is.
- [x] T007 Bind through `host_listeners::bind_tcp` at `rs/browser_bridge/server.rs:73` and `:86`, `rs/files/media/server.rs:52`, `rs/mcp_server/http.rs:49` and `:52`, and `rs/platform_probe.rs:122`; each keeps the guard for as long as its listener lives (store it beside the listener). Run the existing tests of those four modules (`cargo test -j 4 -p haex -- browser_bridge media mcp_server platform_probe`).
- [x] T008 [P] Create `scripts/check-host-listeners.ts` (the repo's `node --test` `check-*.ts` style): fails when a `.rs` file under `src-tauri/src` other than `host_listeners.rs`, its tests, `*_tests.rs`, `*test_support*.rs`, `*test_server*.rs`, `fake*.rs` and `bin/` contains `TcpListener::bind` or `std::net::TcpListener::bind`; include `node:test` cases with a fixture string proving it flags a bare bind and passes a `bind_tcp` call.

### Permission grammar (PR C, first half)

- [x] T009 [P] `rs/extensions/permissions/model.rs:141`: add the arm `(K::Web, "connect") => Some(Self::Connect)` to `Action::parse`; update the doc comment of `Connect` (second use, `web`). In `rs/extensions/permissions/model_tests.rs`: `*` (AnyMethod) does not cover `Connect`; `Connect` covers only itself; `Method("CONNECT")` and `Connect` stay different actions; `(K::Peers, "connect")` still parses as before.
- [x] T010 `rs/extensions/permissions/target.rs`: replace `UrlPattern.port: Option<u16>` by `PortPattern { Default, Exact(u16), Any }` and add `class: AddressClass` to `UrlPattern`; a bracketed IPv6 host with an optional port (`[::1]:3791`) is parsed (the last-colon split and `valid_host` reject it today); `:*` is accepted only when the class is not `Public`; add `WebRequest::parse_socket(value)` that accepts `ws`/`wss` and maps them to `http`/`https` for matching while keeping the scheme the extension gave in a separate field `given_scheme` (for the dialog); `WebRequest::parse` keeps accepting only `http`/`https`. Keep the file under 500 lines: put the class-marker parsing in T011's file.
- [x] T011 Create `rs/extensions/permissions/address_grant.rs` (register in `permissions/mod.rs`): parse the target text of data-model.md ("Target text of the `web` kind"): an optional marker `loopback+` or `lan+` before the scheme; the class of a URL target is the marker, else the class of an IP-literal host, else `Loopback` for `localhost`/`*.localhost`, else `Public`; a marker that contradicts a literal host (`lan+http://127.0.0.1/`) is not understood, so the row is absent (spec 017 FR-022); `Domain` and `Any` are always `Public`; the text round-trips (`Target::parse(kind, text)` then back to the same text). Add `class_covers(grant_class, request_class) -> bool` (equal classes only; a `Public` grant never covers another class). Tests in `rs/extensions/permissions/address_grant_tests.rs` for each rule, with the text in the assertion message, including that `http://[::1]:3791/*` is stored, round-trips and matches.
- [x] T012 `rs/extensions/permissions/model.rs:90-105`: replace the kind-only `is_device_scoped`, `scope_on`, `fits` by `scope_for(kind, target_text, device)` and `fits_target(kind, target_text, vault_device_uuid)` per data-model.md "Scope": `shell` device-scoped; `web` device-scoped when the parsed class is not `Public`; every other kind vault-wide. Update every call site: `rs/extensions/commands/permissions.rs:60,79,190`, `rs/extensions/bridge/permissions.rs:154` (the question's `deviceScoped`), `rs/extensions/permissions/store.rs:109` (`candidates` drops a vault-wide allow of a device-scoped target per target, so `http://127.0.0.1:9000/*` stored vault-wide counts nowhere while a denied row still denies), `rs/extensions/registry/declared_view.rs:19`. Update `rs/extensions/commands/permissions_tests.rs:284-310` and `rs/extensions/registry/install_tests.rs:184` for the new rule and add: a `web` loopback row on another device stays there; a `web` domain row stays vault-wide.
- [x] T013 `rs/extensions/permissions/target.rs` and `evaluate.rs`: add `class: AddressClass` to `WebRequest` (not to the generic `PermissionRequest`: only `web` has one, and no other construction site changes), and make `Target::matches` for `web` require `class_covers(grant.class, request.class)` besides the existing host/port/path match. Tests in `rs/extensions/permissions/evaluate_tests.rs`: a domain grant, `*`, and a name URL grant do not cover `Loopback` or `LocalNetwork`; a literal `127.0.0.1` grant covers `Loopback` only; a `lan+` name grant covers `LocalNetwork` only; `Any` never covers a non-public class; a denial wins over a grant in every class; a grant for `127.0.0.1:3791` covers a request for `localhost:3791` and `[::1]:3791` (one loopback set) but not another port, scheme or path.

---

## Phase 3: User Story 3 - Loopback and the local network are reachable only through a grant that names them (P1) (PR C, second half)

**Goal**: no `*`, domain or name grant, stored or new, reaches a loopback or local-network address, however spelled,
redirected or resolved; the host's own ports are refused under every grant.

**Independent Test**: the injected-resolver tests of T019 pass; quickstart M6 and M7 by hand.

- [x] T014 [US3] Create `rs/extensions/web_address.rs` (register in `extensions/mod.rs`): `trait AddressResolver` with the default `lookup_host` implementation and an injectable test double; `vet(url, grants, device, action, resolver) -> Result<Vetted, BridgeError>` that first checks that some grant of any class covers the name, host, port, path and action (none: the 1004/1002 answer, and **no lookup**: research R2 "Order"), then reads an IP literal directly (no resolution), connects `localhost` and `*.localhost` to `127.0.0.1`/`::1` without a resolver, or resolves the name, classifies every address with `net_class`, keeps only the addresses whose class a grant of the extension covers (T013), and returns the kept addresses or the 1004/1002 answer of `web::check`. Reason on a refusal: `refused_address` (research R12).
- [x] T015 [US3] In `rs/extensions/web_address.rs`: the client cache of research R2b: a `reqwest::Client` per `(host, kept addresses)` built with `resolve_to_addrs` and `.no_proxy()` (as `rs/remote_storage/http.rs:43-48`; `resolve_to_addrs` does not govern a proxied request), in a bounded map of 64 entries, idle 60 s; the key holds the addresses only, never the extension. Test: two requests to one host and address set reuse one client; a changed answer builds another; with `HTTP_PROXY`/`HTTPS_PROXY` set to an unused port a request still connects directly to the vetted address.
- [x] T016 [US3] `rs/extensions/web.rs`: change `check` (`:125`) and `decide` (`:98`) to take an `Action` instead of `&Method`; make `FIXED_HEADERS` (`:34`), `parse_headers` (`:172`), `MAX_REDIRECTS` use `pub(crate)`; call `web_address::vet` for the first request and for every redirect target inside the existing redirect loop; use the cached client from T015 instead of `client()` (`:61`). Keep `web.rs` under 500 lines (it is 452 now): anything that grows goes to `web_address.rs`. Also `check_web` (`:433`, `extension_permissions_check_web`): classify the target by its literal or name rule (`net_class::of_host_name`, `AddressClass::of_ip` for a literal; no lookup) and pass the class to `decide`, so a `*` grant reports `ask` for `127.0.0.1`. Run `cargo test -p haex web_`.
- [x] T017 [US3] In `rs/extensions/web_address.rs`: refuse an address for which `host_listeners::is_own(class, port)` holds (a loopback-class address on any recorded port, whichever loopback address; a local-network address on a port of a listener not bound loopback-only), whatever the grant (FR-015), before any question is raised; answer exactly as a refused class (`refused_address`, the same text) so nothing says which service listens there.
- [x] T018 [US3] The question for a class: `rs/extensions/web.rs` `prompt_target` writes the class marker and the origin (`loopback+http://127.0.0.1:3791/*`, `lan+https://nas.local/*`) when the request's class is not `Public`, and the 1004 `details` gets `addressClass` (`loopback` or `localNetwork`); a target no answer could store is still refused instead of asked.
- [x] T019 [P] [US3] Tests in `rs/extensions/web_address_tests.rs` with the injected resolver, one test per acceptance scenario of US3 (1 to 9) plus: a name whose answer is public at the first lookup and `127.0.0.1` at the second connects to the first vetted address and never the second; a name with a public and a loopback address under a public grant connects only to the public one; a name no grant covers is not resolved (the injected resolver records zero calls) and the question is raised; `64:ff9b::7f00:1` needs a `lan+` grant, not a loopback one; a `check_web` for `127.0.0.1` under a `*` grant is `ask`; each port the host listens on (bridge, media, MCP, via `host_listeners` test binds) is refused with an all-ports loopback grant, and a test listener bound to `0.0.0.0` is refused for a local-network address; the refusal text of an own port equals that of a refused class. Extend `rs/extensions/web_redirects_tests.rs`: a redirect from a granted public address to `http://127.0.0.1:3791/` and to `http://192.168.1.1/` is refused. Messages name the address class and the decision.
- [x] T020 [P] [US3] Stored-grant tests in `rs/extensions/web_requests_tests.rs`: a `*` grant and a domain grant stored before this feature ask again for a loopback and a local-network address (no migration); public requests with them are unaffected; a vault-wide allow of `http://127.0.0.1:9000/*` is ignored and a device-scoped one holds.

- [x] T052 [US2] The minimum class warning for PR C: `address_class` and `all_ports` on the question event only (`rs/extensions/permissions/prompts.rs:28-39`, `rs/extensions/bridge/permissions.rs:154`, bindings regenerated as in T039, which this task takes over for the question event; T039 keeps the declared view), and in `src/components/extensions/PermissionRequestDialog.vue:149` a second paragraph in the existing warning style for a loopback or local-network target, stronger for all ports. No new component yet (E replaces both paragraphs by `PermissionWarning`). Done in PR E instead of PR C.
- [x] T053 [P] [US2] The strings of T052 in `src/i18n/locales/de.json` and `en.json` (the class warnings, the all-ports variant, the unencrypted `ws://` hint), German text for `de`, product name "HaexVault", no "Relay" or "Layout"; T044 adds only what E needs on top. Done in PR E instead of PR C.

**Checkpoint**: PR C is complete. The hole is closed for HTTP, and no class question appears without its warning.

---

## Phase 4: User Story 1 - An extension talks to a WebSocket service through the host (P1) (PR D, first half)

**Goal**: open, send, receive and close text and binary messages through the host, under `web` / `connect`.

**Independent Test**: T031 against the local test server; quickstart M1.

- [x] T021 [US1] `git mv rs/extensions/shell/flow.rs rs/extensions/flow.rs`, make it `pub(crate)`, register it in `extensions/mod.rs`, update the imports in `rs/extensions/shell/session.rs` and `rs/extensions/shell/mod.rs`, and move `flow_tests.rs` and `flow_test_support.rs` with it. No behaviour change. Run `cargo test -j 4 -p haex -- shell flow`.
- [x] T022 [US1] `rs/extensions/flow.rs`: add `wait_for_room_async` (a `tokio::sync::Notify` where the shell's `Flow` has a `Condvar`) and a byte count beside the message count: `Flow::with_window(messages, bytes)`; `WINDOW` stays 32 and the byte window for a connection is 4 MiB; the shell passes no bytes and is unchanged. Add a strict mode for connections (`Flow::strict`): no stall rule and no "never acknowledged is not waited for" relaxation, the window is never bypassed; the shell keeps both. Tests in `flow_tests.rs`: the byte window blocks before 32 small messages when each is large; the async wait goes on when acknowledged, closed, ended or stalled (2 s), like the blocking one.
- [x] T023 [P] [US1] `rs/extensions/bridge/events.rs`: add `emit_to_frame(emitter, host, extension_id, frame, event_type, data)` beside `emit_to_frames` (`:17`); a test that a second frame of the same extension and a frame of another extension receive nothing.
- [x] T024 [P] [US1] Create `rs/extensions/sockets/limits.rs` with the constants verbatim from data-model.md: 8 connections per extension, 64 per host, 256 KiB per message in either direction, 32 queued sends per connection, flow window 32 messages and 4 MiB, handshake 30 s (the extension's run-time limit if lower), close wait 2 s, at most 16 sub-protocol tokens of at most 64 bytes each.
- [x] T025 [US1] Create `rs/extensions/sockets/connection.rs`: the connect pipeline of research R1 and R10. `web_address::vet` with `Action::Connect`; `TcpStream::connect` to the vetted address; for `wss` TLS with `mail::tls_config` and a server name (make `tls_config` and `tls` in `rs/extensions/mail/connect.rs:69,88` `pub(crate)`; no change for mail); `tokio_tungstenite::client_async_with_config` with `WebSocketConfig` max message and frame size 256 KiB; the request carries the extension's headers minus `FIXED_HEADERS` plus `origin`, `sec-websocket-key`, `sec-websocket-version`, `sec-websocket-protocol`, `sec-websocket-extensions` as fixed; a chosen sub-protocol that was not offered fails the handshake; a `3xx` answer (`tungstenite::Error::Http`) is followed manually up to `MAX_REDIRECTS`, every target vetted again, `Authorization`, `Cookie` and `Proxy-Authorization` dropped when the origin changes; the host sends no `Origin`. A reader task and a writer task per connection. The registry entry (T026) is created before the handshake starts, and before the handle is returned the grant (`Action::Connect`, same class) and the frame's ownership are checked again; if either is gone the socket is closed and the call fails (FR-010). The reader starts emitting only after the answer of `open` has been sent.
- [x] T026 [US1] Create `rs/extensions/sockets/registry.rs`: `SocketState` holding connections by handle (random, unique), their owner `extension_id` and `frame`, the per-extension and per-host counts of `limits.rs`, a `CancellationToken` each; `get(frame, handle)` finds nothing for another frame, another extension or a closed handle, with the same not-found answer for all (FR-009).
- [x] T027 [US1] Create `rs/extensions/sockets/mod.rs` (with `MODULE`), `sockets/methods.rs` and `rs/extensions/bridge/allowlist/sockets.rs` (chain it in `allowlist.rs:14-17` like `mail` and `storage`): `extension_web_socket_open`, `_send`, `_ack`, `_close` exactly as `contracts/bridge-methods.md` (params, answers, error table, `details`). `open` checks `Action::Connect` through `web_address` and raises 1004 with `{resourceType: "web", action: "connect", target, addressClass?}`; protocols over 16 tokens or 64 bytes, a fixed header, or a scheme other than `ws`/`wss` is 3001.
- [x] T028 [US1] `rs/extensions/host.rs:118`: add `pub sockets: sockets::SocketState` beside `shells` and construct it where `shells` is.
- [x] T029 [P] [US1] `rs/extensions/bridge/backend_methods.rs:26`: add the four method names to `NOT_FOR_BACKENDS` and a test in `backend_methods_tests.rs` that `backend_allows` is false for each and true for `extension_web_fetch` (FR-020, research R11).
- [x] T030 [P] [US1] Create `rs/extensions/sockets/test_support.rs`: a local WebSocket server on `127.0.0.1:0` (via `host_listeners` is not needed; tests bind directly in `#[cfg(test)]`, which the check script excludes) built with `tokio_tungstenite::accept_hdr_async`: echo, flood (N messages as fast as the peer reads), redirect (`302` to another test server), close with a code, a sub-protocol choice, a handshake that never answers.
- [x] T031 [US1] Tests in `rs/extensions/sockets/sockets_tests.rs` on the bridge fixture used by `rs/extensions/shell/shell_flow_tests.rs`: US1 scenarios 1 to 6 (open and handle; text and binary in order in both directions; events carry the handle and the kind; no grant raises the question and repeats; `GET`+`POST` without `connect` is not allowed; `*` without `connect` is not allowed); a `ws://` target needs the `http` form of the grant; a sub-protocol round trip; a fixed header is 3001; a redirect is followed and re-vetted; a foreign frame's and a foreign extension's handle finds nothing. Messages name the handshake status and the close code.

---

## Phase 5: User Story 4 - A flood or a slow reader cannot exhaust the app (P2) (PR D, second half)

**Goal**: every queue and count is bounded.

**Independent Test**: T035; quickstart M3.

- [x] T032 [US4] `rs/extensions/sockets/connection.rs`: the receive loop waits for room (`Flow::wait_for_room_async` with the frames that are open) before it reads the next message, counts it (`sent`, bytes included) before the event goes out, and so slows the server through TCP; `extension_web_socket_ack` calls `Flow::acknowledge`; `forget` is called when a frame's page loads anew (hook in T037). The window is strict (T022): a frame that never acknowledges, or is silent for any time, leaves the reader waiting at 32 messages or 4 MiB; nothing resumes reading by itself.
- [x] T033 [US4] Send path and sizes in `rs/extensions/sockets/connection.rs` and `methods.rs`: a bounded channel of 32 messages feeds the writer task; a full channel fails `send` with 7000 `{reason: "limit"}`; a message over 256 KiB (decoded) fails `send` with 7000; a received message over the limit closes the connection with code 1009 and the frame gets `web:socket-error {reason: "limit"}` then `web:socket-close`.
- [x] T034 [US4] Count limits in `rs/extensions/sockets/registry.rs`: the ninth connection of an extension and the sixty-fifth of the host fail `open` with 7000 `{reason: "limit"}` and leave the open ones alone; the handshake time bound maps to `timed_out`.
- [x] T035 [P] [US4] Tests in `rs/extensions/sockets/sockets_flow_tests.rs`: a flooding server with a slow acknowledging frame stops being read at 32 messages and at 4 MiB, whichever first (assert the unacknowledged count and bytes at every step); a frame that never acknowledges leaves the reader waiting with the count held at 32 for 5 s (no bypass after 2 s), and the connection still closes cleanly from the extension's side; the ninth and sixty-fifth connection; a message of 256 KiB passes and one byte more fails both ways; the 33rd queued send fails; an acknowledgement above what was sent is cut. Assertion messages name the counts.

- [x] T054 [US4] The idle rule for the window (FR-022): `rs/extensions/sockets/connection.rs` waits for room at most 60 s without an acknowledgement (`Flow::acknowledgements` tells whether one came meanwhile; one that does not free enough room starts the time anew); then `web:socket-error {timed_out}` and `web:socket-close {1001, "idle"}`, and the peer gets a close frame. The times are `limits::Timing`, set short by tests (`SocketState::set_timing`). Tests in `sockets_idle_tests.rs`: a flood that nobody acknowledges closes after the time; one acknowledgement per 300 ms keeps a full window alive past three times the limit. `flow_tests.rs`: every acknowledgement is counted.
- [x] T055 [US4] Liveness (FR-023): `rs/extensions/sockets/writer.rs` sends a ping every 30 s; the reader closes a connection from which no frame came for 60 s (counted only while it reads) with `web:socket-error {timed_out}` and `web:socket-close {1006}`. Tests in `sockets_idle_tests.rs`: a server that reads nothing is closed; an echo server that answers pings stays open for three times the limit and sees the pings.

**Checkpoint**: PR D's first two stories work; US5 below completes PR D.

---

## Phase 6: User Story 5 - A connection ends when its owner does (P2) (PR D, third half)

**Goal**: no connection outlives its frame, extension, grant or the vault.

**Independent Test**: T038; quickstart M4.

- [x] T036 [US5] `rs/extensions/sockets/registry.rs`: `end_frame(frame)`, `end_extension(extension_id)`, `end_revoked(db, device)` (the `end_revoked_watches` pattern in `rs/extensions/commands/permissions.rs`: re-evaluate each open connection's grant and end those no longer allowed), `end_all()`; each also cancels connections still in `Opening` (the handshake future is dropped, no handle is returned); each ends by cancelling the token, sending a close frame and waiting at most 2 s; after the end no event for the handle reaches any frame.
- [x] T037 [US5] Call the ends beside the matching shell and watch calls: `rs/extensions/commands/frames.rs:127-128` (frame closed: `end_frame` for that frame, not only when it was the last) and `:150` (frame reloaded: `end_frame` for that frame, and `Flow::forget` for its other state), `rs/extensions/commands/manage.rs:74,123` and `rs/extensions/registry/lifecycle.rs:148` (disable, remove, unload: `end_extension`), `rs/extensions/commands/permissions.rs` (`record`, `set`, `remove`: `end_revoked`), and the vault's close in `rs/extensions/host.rs:206` (`end_all`).
- [x] T038 [P] [US5] Tests in `rs/extensions/sockets/sockets_end_tests.rs`: US5 scenarios 1 to 6, one test per end event (tab closed, page reloaded, extension deactivated, removed, development extension unloaded, `connect` grant withdrawn, vault closed); the server sees the close within 2 s each time; the same for a frame closed, an extension removed and a grant withdrawn during a handshake that never answers (no handle is returned, the server sees the connection close); no event after the end; a server-initiated close reaches the frame with the code; a dropped connection gives `1006`. Messages name which end event and what the server saw.

- [x] T056 [US5] Tests for the review follow-ups of PR D that were fixed without one: the name TLS verifies (IPv6 without brackets), the grants a redirect hop reads again (`sockets_dial_tests.rs`), a protocol error after the upgrade, the code a close carries, a failed write ending the connection for a waiting reader, a writer stuck in a send released by the finished reader, and grants that cannot be read ending that extension's connections (`sockets_close_tests.rs`).

- [x] T057 [US5] An extension with several frames that unloads closes every socket of every frame: `sockets_idle_tests.rs::an_unloaded_extension_closes_every_socket_of_all_its_frames`.

**Checkpoint**: PR D is complete.

---

## Phase 7: User Story 2 - An extension uses a program the person installed (P1) (PR E)

**Goal**: the dialogs tell a program on this computer or a device in the network apart, grants hold per device, a manifest can declare them.

**Independent Test**: T043 component checks; quickstart M2 and M5 by hand.

- [x] T039 [US2] `rs/extensions/permissions/prompts.rs:28-39`, `rs/extensions/registry/declared_view.rs`, `rs/extensions/bridge/permissions.rs:154`: add `address_class: Option<String>` (`loopback` or `localNetwork`) and `all_ports: bool` to the declared view (the question event got them in T052; `ts-rs`), set `device_scoped` through `scope_for` (T012). Regenerate the bindings in `src/types/bindings/PermissionRequestEvent.ts` and `DeclaredPermissionView.ts` the way the repo does (the `ts-rs` export in the test run); do not edit them by hand. Done in PR E, with the same two fields on `PermissionView` of the settings list (T045 needs them there); one helper, `AddressNote::of` (`permissions/address_grant.rs`), computes them for all three.
- [x] T040 [US2] `rs/extensions/permissions/manifest_map.rs`: a manifest `web`/`http` entry accepts the action `connect` and a class-marked target (`loopback+http://127.0.0.1:*/*`); an unreadable one is listed as invalid as before; the install flow stores a class grant for this device only. Tests in `rs/extensions/permissions/manifest_map_tests.rs` and `rs/extensions/registry/install_tests.rs` (a manifest with `shell` and a loopback target stores the second device-scoped; one with `*` and `connect` keeps them separate). Done in PR E. The mapping had one gap: a manifest `connect` was upper-cased like an HTTP method and read as the method `CONNECT`; it is now the action `connect` (any spelling).
- [x] T041 [P] [US2] `DESIGN.md` §4: add the row for `PermissionWarning` (plan `## UI Building Blocks`, "New"). `src/lib/extensions/permissionScope.ts:29`: add `warnsFor(kind, action, addressClass)` replacing the two separate checks; add a check in `scripts/check-extensions-permission-scope.ts` (new file, picked up by `check:extensions` through its `check-extensions-*.ts` glob) for the wildcard, the loopback class, the local-network class and "no warning for a public target". Done in PR E. `scripts/check-extensions-permission-scope.ts` already existed, so the checks went into it (and the group check); `warnsFor(kind, action, target, addressClass)` takes the target because the wildcard test reads it.
- [x] T042 [P] [US2] Create `src/components/extensions/PermissionWarning.vue`: variants `caution` and `danger`, slot for the text, `role="alert"`, the markup of the current shell paragraph (`PermissionRequestDialog.vue:149-155`: `rounded-xl bg-destructive/10 px-3 py-2 text-sm text-destructive`) with the warning triangle so status never relies on colour alone (DESIGN.md §7). Done in PR E.
- [x] T043 [US2] Use it: `src/components/extensions/PermissionRequestDialog.vue:149` (replace the inline shell paragraph; add the class warnings, `danger` for all ports), `PermissionSummary.vue` (the class label, the all-ports form spelled out, `ws://` shown as unencrypted), `PermissionGroup.vue` (prop `wildcard` becomes `warn`), `InstallDialog.vue` (compute `warn` with `warnsFor`; the per-device marker at `:332` already follows `deviceScoped`). Done in PR E. The question cannot tell `ws://` from `http://` (a socket is matched as `http`, plan R4), so the summary says "not encrypted" for any plain-`http` class target; the group prop `wide` became `warn`.
- [x] T044 [P] [US2] Strings in `src/i18n/locales/de.json` and `en.json` under `extensions.permissionRequest` and the summary: the loopback warning ("a program on this computer which HaexVault does not control"), the local-network warning ("a device in your network"), the all-ports variant, the unencrypted `ws://` hint, the class labels. German text for `de`, product name "HaexVault", no "Relay" or "Layout". Done in PR E (`groupWide` became `groupWarn`).
- [x] T045 [US2] `src/components/settings/extensions/ExtensionPermissionsView.vue`: list a class grant with its class label and its device; withdrawing uses the existing control and ends the connections (T037). Done in PR E: the row passes the class and the all-ports flag to the summary; the scope text of the row already named the device.
- [x] T046 [P] [US2] An e2e scenario `scripts/e2e/scenarios/extension-loopback-question.test.ts` in the style of `extension-agent-tools.test.ts`: a test extension requests a loopback address, the question shows the class warning and the per-device note, and "Verweigern" denies. Not a gate (e2e runs on `main`), written with diagnostics from the start. Done in PR E (written blind, not run here).

**Checkpoint**: PR E is complete; the stories work together.

---

## Phase 8: Polish and cross-cutting (PRs F and G)

- [x] T047 vault-sdk (separate repository, own PR and release): `src/api/webSocket.ts` and the commands in `src/commands/web.ts` as `contracts/sdk-api.md`; acknowledge after listeners ran, one `extension_web_socket_ack` per socket per tick, handler registered first (`src/api/shell.ts:53-90` is the model), early events and messages before the first listener held and delivered in order (`contracts/sdk-api.md`), `supported === false` on 8000; tests beside `src/api/__tests__/shell.test.ts`. Push the branch to `haex-space/vault-sdk` with the haex-space token. Done: haex-space/vault-sdk#149 (`client.web.socket`; the shell's unsupported check moved to `api/unsupported.ts`).
- [x] T048 [P] Write the contracts into the sources they belong to: `specs/017-extension-host/contracts/bridge.md` (the four methods, three events, errors), `specs/017-extension-host/contracts/permissions.md` (the delta of `contracts/permissions-delta.md`), `specs/017-extension-host/spec.md` US8 scenario 3 (one sentence: a connection the host holds is not a connection past it), `specs/110-wasm-extension-backend/contracts/bridge-backend.md` §2 and its spec's amendment note (the WebSocket exception, FR-020). Done in PR G: the permission delta is §Address classes and WebSockets of 017 `contracts/permissions.md`; the four methods and three events were already in 017 `bridge.md` and 110 `bridge-backend.md` (PR D); the 017 US8 scenario 3 sentence and the 110 amendment note are added. The delta now says the not-encrypted hint covers any plain `http` class target.
- [ ] T049 Run quickstart M1 to M8 by hand and record the results (and the answer to "does T3 Code accept a handshake without `Origin`", research R10) in `quickstart.md`; if it does not, add the `origin` option under the class and `connect` rules as its own task before closing. Not done by PR G: it needs running builds of C to F and a real T3 Code; it stays open.
- [x] T050 [P] Release-notes line: extensions that reached a program on this computer or a device in the network through a `*` or domain grant ask again after the update (plan Assumptions); put it where the repository keeps release notes, with the rollback note of the spec's Assumptions (an older host ignores a class row; a remembered class denial is then not applied on that device) and the note that vault-wide grants naming an IP literal or `localhost` ask again. Done in PR G: the repository keeps no release-notes file (`release.yml` writes a fixed header plus the merged pull requests), so the lines are in `docs/release-notes/unreleased.md` for whoever cuts the release to paste.
- [x] T051 CI parity before each PR of the stack: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, the targeted `cargo test -p haex` filters of the delivery, `pnpm typecheck`, `pnpm check:extensions`, `pnpm check:host-listeners`, and a check that no source file passed 500 lines (`web.rs`, `permissions/target.rs`). Done for every PR of the stack as it was opened (fmt, clippy in both feature sets, the targeted tests, `typecheck`, `check:extensions`, `check:host-listeners`); no source file of the stack is over 500 lines.

---

## Dependencies and order

- Phase 1 → Phase 2 → Phase 3 (US3) → Phase 4 (US1) → Phases 5 and 6 (US4, US5; same PR as US1, parallel after T031) → Phase 7 (US2; needs T012, T013, T039 only from the Rust side, so it may start after Phase 3).
- Phase 8: T047 after Phase 4's methods are fixed (T027); T048 any time after Phase 4; T049 after Phases 4 to 7.
- T052 and T053 (PR C) need T012 and T018; T039 (PR E) then covers the declared view only.
- Within Phase 2: T002 → T003, T004; T005 → T006, T007; T008 independent; T009, T010 → T011 → T012 → T013.
- US1's T021 → T022 → T032; T025 needs T014 to T016 and T024; T027 needs T025, T026.

## Parallel examples

- Phase 2: T002, T005, T008, T009 at the same time (four different files); then T003, T006, T010.
- Phase 4: T023, T024, T029, T030 at the same time; T021 and T022 on one branch (same file).
- Phase 7: T041, T042, T044 at the same time (a TypeScript file, a component, two locale files).

## Implementation strategy

1. **Smallest useful stop**: Phases 1 to 3. The hole that exists today (a name that resolves to loopback or the local
   network, an own port reachable through a wildcard) is closed for HTTP, with no WebSocket yet. Ship it as PRs B and C.
2. **Then** Phases 4 to 6 as PR D: WebSocket with its bounds and ends, tested without UI.
3. **Then** Phase 7 (PR E), the SDK (PR F, T047) and the polish (PR G).
4. Every PR is green on its own; a stack member never leaves `main` red.
