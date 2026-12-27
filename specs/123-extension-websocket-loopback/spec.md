# Feature Specification: WebSocket and loopback targets for the `web` permission

**Feature Branch**: `docs/123-extension-websocket-loopback`

**Created**: 2026-12-17

**Status**: Implemented (manual T049 open)

**Input**: User description (operator, 2026-12-17): an extension must be able to open a WebSocket, through the host and
never past it. The host holds the connection; the frame gets a handle and events. The connection is checked against the
existing `web` permission with a new action `connect` and the same target matching as HTTP (`ws`/`wss` map to
`http`/`https` targets, every redirect or upgrade is rechecked). Backpressure works like `shell:output` with `ack`;
connections, messages and lifetimes are bounded. Loopback targets (`127.0.0.1`, `localhost`, `::1`) for `web`, HTTP and
WebSocket, must be examined and decided explicitly: if permitted, with an explicit warning in the permission dialog,
because a local server is not under the host's control, and device-scoped like `shell`. The motivation is an extension
that uses a backend the person installed themselves (first example: T3 Code, started with `t3 serve` through the
existing `shell` permission, which serves its own UI and talks WebSocket). Native code shipped inside a bundle stays
refused (ADR-0030) and no sandbox is built here. Out of scope: a reverse proxy that serves a third-party UI under the
extension's origin, the IDE feature itself, WebSocket servers inside the host. Clarified the same day: the rule that
makes loopback explicit applies equally to addresses in the local network (see Clarifications).

## Background

An extension frame has no network of its own (spec 017 US8, FR-050, FR-051; the frame's CSP and sandbox). Every request
goes through the host and needs a `web` permission for its method and address; the host follows redirects itself and
checks each target with the same rule. Spec 017 US8 scenario 3 states that a frame which tries to open a network
connection past the host (fetch from the frame, image, form, WebSocket, embedded page) always fails, whatever it holds.

Four findings from reading the code (`main` at `d31282ea6`) and the specs shape this spec:

- **There is no WebSocket through the host.** The `web` permission knows HTTP methods and `*` as actions; the bridge
  has `extension_web_fetch` (request and response, with a size cap) and `extension_web_open` (the system browser).
  Scenario 3 forbids a connection past the host. It does not forbid one the host holds itself; there is simply none.
  A long-lived, message-oriented connection cannot be built from request and response.
- **The host already knows how to stream with backpressure.** The `shell` kind delivers output as events and slows the
  reader until the frame acknowledges (`shell:output`, `ack`, a window of 32 messages, a stall rule of 2 s, a frame
  that never acknowledges is not waited for). A WebSocket needs the same behaviour in the same shape.
- **Loopback is not a decision yet; it is an accident.** `web.rs` matches a request by the name in the address and never
  looks at the address that name resolves to. A grant for `*.example.org` therefore reaches `127.0.0.1` if that name
  resolves there (a name an attacker controls can do that, and can change its answer between two lookups), and a grant
  that names `http://127.0.0.1:9000/*` reaches a local program without any hint in the dialog that it is one. Both are
  the same fact: the host treats a program on the person's own computer like any website. The same holds for a device in
  the person's own network (a router, a NAS, a printer): a name an attacker controls can resolve to `192.168.1.1`.
- **A local program is what the person installed, not what the extension shipped.** ADR-0030 and spec 110 keep native
  code out of bundles, in the vault process and as a helper process, and say a signature names an author but limits
  no behaviour. This spec does not change that. An extension may _use_ a program the person installed (and, with the
  `shell` permission it already can have, start it or install it); it never ships one.

The shape of the change:

- A new action `connect` on the `web` kind, matched against the same targets as HTTP; a new family of bridge calls and
  events for one WebSocket connection held by the host; the same flow control as `shell`.
- Loopback becomes a named class of address. It is reachable only through a grant that names it, the dialog says what
  it is, and the grant belongs to the device it was given on, like `shell`.

## Clarifications

### Session 2026-12-17 (operator decisions)

- Q: Does a WebSocket need its own permission kind? → A: No. A new action `connect` on the existing `web` kind, with the
  target forms and matching of HTTP; `ws://` and `wss://` addresses are matched as `http://` and `https://`.
- Q: May a frame open a WebSocket itself? → A: No. Spec 017 US8 scenario 3 and the frame's CSP are unchanged. Every
  connection is held by the host.
- Q: Is there a sandbox for the programs an extension talks to? → A: No. A program the person installed runs with the
  person's rights, and the `shell` permission already says so. This spec only makes the difference visible in the
  dialogs and in the address checks.
- Q: Is a native program allowed inside a bundle? → A: No (ADR-0030, unchanged).
- Q: Who provides a program an extension needs beyond the host (a local server such as T3 Code)? → A: The extension and
  the person. The host neither installs, starts, supervises nor checks it. An extension may run a start-up script
  through its `shell` permission when it opens; that is its own responsibility, not the host's.

### Session 2026-12-17 (clarifications answered by the operator)

- Q: Do the loopback rules also apply to `web` grants that were stored before this feature? → A: Yes (option A). A `*`
  or domain grant never covered "programs on this computer" in the person's mind; the rule is evaluated per request
  (FR-014, US3 scenario 4).
- Q: Does a spec 110 WebAssembly backend get WebSocket? → A: No (option A, FR-020). It is a short-lived compute module
  inside the host, not a server; an invocation cannot hold a connection.

### Session 2026-12-17 (speckit-clarify)

- Q: May a loopback grant reach HaexVault's own local services (the browser bridge, the media server, the MCP server)?
  → A: No. The host refuses every address and port it listens on itself, whatever the grant, including services added
  later (FR-015).
- Q: Does the same rule apply to addresses in the local network (private and link-local ranges), or only to the person's
  own machine? → A: It applies to both (option B). The local network is a second address class with its own warning and
  its own grant; a name that resolves there needs it, `*` and domain grants do not cover it, stored grants are not
  exempt (FR-011 to FR-014, FR-016, FR-017).

### Session 2026-12-18 (operator decisions, review of PR D)

- Q: May a connection stay open for ever without anything happening? → A: Not when nobody is on the other side of
  it. A full window that the frame never acknowledges ends the connection after 60 s (FR-022); the host pings every
  30 s and ends a connection from which nothing comes for 60 s (FR-023). A connection with no traffic but a live page
  and a live peer stays open (FR-005).
- Q: Do all sockets of a frame or extension close when it unloads? → A: Yes, as FR-010 says; a test covers an
  extension with several frames (T057).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An extension talks to a WebSocket service through the host (Priority: P1)

An extension for a live service (a chat network, a price feed, a collaborative editor) opens a connection to
`wss://live.example.org/socket`, sends and receives text and binary messages and closes it. Today it can only poll over
HTTP.

**Why this priority**: it is the capability itself; everything else limits or uses it.

**Independent Test**: a test extension with a `web` grant `connect` for a local test server's address opens a
connection, exchanges messages in both directions, and closes it. Without the grant the same call raises the permission
question and, once answered, repeats.

**Acceptance Scenarios**:

1. **Given** a grant `connect` for `https://live.example.org/*`, **When** the extension opens `wss://live.example.org/socket`,
   **Then** the host opens the connection and the extension receives a handle.
2. **Given** an open connection, **When** the extension sends a text message and a binary message, **Then** the server
   receives both, in order, as text and as binary.
3. **Given** an open connection, **When** the server sends messages, **Then** the extension receives them in order as
   events carrying the handle, each marked text or binary.
4. **Given** no grant for the address, **When** the extension opens it, **Then** the host asks the person, as it does for
   HTTP, and the extension repeats the call after the answer.
5. **Given** a grant for `GET` and `POST` on the same address but not `connect`, **When** the extension opens a
   connection, **Then** it is not allowed.
6. **Given** a grant `*` (any HTTP method) on the same address, **When** the extension opens a connection, **Then** it
   is not allowed: `connect` is named on its own (see Assumptions).

---

### User Story 2 - An extension uses a program the person installed on their own computer (Priority: P1)

The person installs T3 Code (or any local server) themselves. An extension that needs it asks for two permissions: the
`shell` permission to start `t3 serve` (or to install it, on a desktop), and a `web` grant for the loopback address the
server listens on, for HTTP and for `connect`. The dialog says plainly that the second grant lets the extension talk to
a program on this computer, which the host does not control.

**Why this priority**: it is the reason for the feature. Without it the WebSocket of US1 would work for the internet
only, and the first real extension (an IDE around a local agent server) would still be impossible.

**Independent Test**: a test extension starts a local test server through `shell`, then talks HTTP and WebSocket to it
on loopback, with the grants given in the dialogs; the dialogs are inspected for the warning text, and the grant is
inspected for its device scope.

**Acceptance Scenarios**:

1. **Given** a manifest that declares a `web` target on loopback, **When** the person installs the extension, **Then**
   the install dialog lists the target with a warning that names it as "a program on this computer", in the same
   prominence as a grant of `*`.
2. **Given** a loopback grant for `http://127.0.0.1:3791/*` and `connect`, **When** the extension sends an HTTP request
   and opens a WebSocket to that address, **Then** both reach the local server.
3. **Given** a loopback grant on this device, **When** the same vault is opened on a second device, **Then** the grant
   is not there; the extension asks again on that device (a local server runs on one device).
4. **Given** a manifest that names loopback with all ports, **When** the dialog is shown, **Then** it says the extension
   may reach any program on this computer, in stronger words than for one port.
5. **Given** an extension that is not installed with a loopback grant, **When** it requests `http://127.0.0.1:3791/`,
   **Then** the host asks with the loopback warning; it never treats the address as an ordinary website.

---

### User Story 3 - Loopback and the local network are reachable only through a grant that names them (Priority: P1)

A grant for a website, a wildcard, or `*` never silently reaches a program on this computer or a device in the person's
network, however the address is spelled, redirected or resolved.

**Why this priority**: today the name in an address decides, and the address it resolves to does not (Background). A
feature that makes local servers attractive targets must close that first, or a hostile website reaches them through an
ordinary grant.

**Independent Test**: tests with a test resolver: a name that resolves to loopback, a redirect from a granted public
address to a loopback address, a name whose answer changes between two lookups, IPv4-mapped IPv6 spellings, an address
in decimal or hexadecimal form, and the same set for addresses in the local network. Each is refused unless a grant of
the right class (loopback or local network) covers the address that would be connected to.

**Acceptance Scenarios**:

1. **Given** a grant for `*.example.org` and a name `app.example.org` that resolves to `127.0.0.1`, **When** the
   extension requests it (HTTP or `connect`), **Then** the host does not connect, because the address it would
   connect to is loopback and no loopback grant covers it; it raises the question of the loopback class (1004, naming
   the class) and the request goes out only after a grant of that class exists.
2. **Given** a grant for `https://public.example.org/*` and a response that redirects to `http://127.0.0.1:3791/`,
   **When** the host follows redirects, **Then** the redirect target is refused (it needs its own loopback grant).
3. **Given** a name whose answer is public at the first lookup and `127.0.0.1` at the second, **When** the host connects,
   **Then** it connects to the address it checked, so the second answer is never used.
4. **Given** a grant `*` (any address) or a domain grant that a person gave to an installed extension before this
   feature, **When** the extension requests a loopback address, **Then** the loopback rule applies to it as to a new
   grant: it does not cover loopback, and the host asks for a loopback grant (stored grants are not exempt).
5. **Given** the spellings `127.1`, `2130706433`, `0x7f.0.0.1`, `[::ffff:127.0.0.1]`, `[::1]`, `0.0.0.0`, `[::]` and
   `localhost.`, **When** the extension requests them, **Then** each is recognised as loopback and treated alike; and
   **Given** `[64:ff9b::7f00:1]` (an address that a NAT64 gateway translates to `127.0.0.1` away from this device),
   **Then** it is not "a program on this computer": it is classified as local network.

6. **Given** a loopback grant with all ports and a port on which HaexVault itself listens (the browser bridge, the media
   server, the MCP server), **When** the extension requests it by HTTP or `connect`, **Then** the host refuses, whatever
   the grant, and the answer does not say which service listens there.

7. **Given** a grant for `*.example.org` and a name `nas.example.org` that resolves to `192.168.1.20`, **When** the
   extension requests it (HTTP or `connect`), **Then** the host does not connect, because the address it would
   connect to is in the local network and no local-network grant covers it; it raises the question of the
   local-network class (1004, naming the class).
8. **Given** a grant for a public address and a redirect to `http://192.168.1.1/`, **When** the host follows redirects,
   **Then** the redirect target is refused (it needs its own local-network grant).
9. **Given** a local-network grant for `http://192.168.1.20:8080/*`, **When** the extension requests exactly that
   address, **Then** the request is allowed, and the dialog that created the grant named it as "a device in your
   network".

---

### User Story 4 - A flood or a slow reader cannot exhaust the app (Priority: P2)

A server that sends faster than the extension reads, or an extension that opens too many connections or sends huge
messages, costs the person a bounded amount of memory and nothing else.

**Why this priority**: a long-lived connection is a new way to grow memory without limit; the existing request and
response model had a cap per answer, and a stream has none unless this spec states one.

**Independent Test**: a test server floods; the frame acknowledges slowly, then never; the extension opens connections
until the limit; it sends a message over the size limit. Memory held by the host per connection stays at a fixed bound,
and the error codes are the documented ones.

**Acceptance Scenarios**:

1. **Given** a server that sends continuously, **When** the frame acknowledges more slowly than the messages arrive,
   **Then** the host stops reading from the connection once 32 unacknowledged messages are out, and the server's
   sending slows through the transport; the host holds no unbounded queue.
2. **Given** a frame that never acknowledges (a page still loading, a hung page, a caller that does not use the SDK),
   **When** messages arrive, **Then** the host stops reading after 32 unacknowledged messages and waits; unlike `shell`
   there is no stall rule that resumes reading, because that would bypass the bound. After 60 s without an
   acknowledgement the host closes the connection (FR-022); until then, and whenever the frame acknowledges, the server's
   sending is slowed through the transport.
3. **Given** an extension at its limit of open connections, **When** it opens one more, **Then** the call is refused
   with the limit error and the open ones are unaffected.
4. **Given** a message over the size limit, in either direction, **When** it is sent or received, **Then** the sending
   call fails with the limit error; a received one closes the connection with the standard "message too big" close
   code and the extension is told why.
5. **Given** an extension that sends faster than the connection takes, **When** its queue of waiting messages is full,
   **Then** the next send fails with the limit error instead of growing a queue.
6. **Given** a peer that does not answer the host's pings, **When** nothing has come from it for 60 s, **Then** the
   host closes the connection and the frame is told (FR-023).

---

### User Story 5 - A connection ends when its owner does (Priority: P2)

A connection never outlives the frame that opened it, the extension, the permission it was opened under, or the vault.

**Why this priority**: an open socket is a standing access; an extension that was removed or whose permission was
withdrawn must not keep talking.

**Independent Test**: for each end event (tab closed, frame reloaded, extension deactivated, removed, development
extension unloaded, permission withdrawn, vault locked, closed or logged out) check, on the server side, that the
connection closes and no event reaches a frame afterwards.

**Acceptance Scenarios**:

1. **Given** an open connection, **When** the frame's tab closes or the frame loads a new page, **Then** the host
   closes the connection and drops its events.
2. **Given** an open connection, **When** the extension is deactivated, removed or unloaded, **Then** it closes and any
   call on the handle finds nothing.
3. **Given** an open connection, **When** the person withdraws the `connect` grant it was opened under, **Then** it
   closes at once (the same rule as spec 109 FR-005 for streams).
4. **Given** an open connection, **When** the vault is locked, closed or logged out, **Then** it closes with the
   process or the session.
5. **Given** a handle from the frame of one extension, **When** another frame or another extension names it, **Then**
   the call finds nothing and reveals nothing about the handle.
6. **Given** a server that closes the connection or a network that drops it, **When** that happens, **Then** the
   extension receives a close event with the code, or a failure event without an address in its text.

---

### Edge Cases

- A handshake that takes too long: the open call fails with the web error after the extension's run-time limit.
- A server that needs an `Origin` header (some servers check it): the host sends none unless the plan decides to offer
  one; this is a known limit and appears in the answer to a refused handshake (see Assumptions).
- A server that selects a sub-protocol the extension did not offer: the host fails the handshake.
- A redirect on the handshake (`3xx` instead of `101`): followed by the host up to the redirect limit, each target
  checked as in US3, credentials dropped when the origin changes.
- `wss://` to a server with an invalid certificate: refused; no override for an extension.
- `ws://` to a public address: allowed only with a grant for the `http` form of that address; the dialog shows the
  scheme, so the person sees that it is unencrypted.
- Messages and a close that arrive before `open` has returned or before the extension has registered a listener: the
  host starts reading only after it has sent the answer of `open`, and the SDK holds events of a handle it does not
  know yet and messages before the first listener, up to the window (32 messages, 4 MiB) and one terminal event; none
  is dropped silently, and an acknowledgement is sent only after delivery (`contracts/sdk-api.md`).
- An extension that opens connections and never closes them: ends with the frame (US5) and is bounded (US4).
- A frame whose page loads anew: its connections close; the new page starts with none (like shell sessions).
- IPv6 literals: `[::1]` is loopback; `[fe80::1]` is link-local and so in the local network. A zone identifier
  (`[fe80::1%eth0]`) is not accepted by the URL parser: the call fails as invalid input (3001), so a zone cannot be used
  to name an interface.
- A name in `.local` (multicast DNS) or an address on a VPN (a tailnet): classified by the address it resolves to, like any
  other name. A tailnet address (`100.64.0.0/10`) is in the local network.
- The loopback address of another device in a synced vault: meaningless on that device; the grant does not travel (US2).
- A service of HaexVault that starts or changes its port while an extension is running: the next request sees the new
  port as refused; a connection already open to a port that a host service takes over later is closed.
- A local program that listens on a port the extension chose at run time: covered by the "all ports on loopback" form,
  with its stronger warning (US2 scenario 4).
- A WebAssembly backend (spec 110) that calls a WebSocket method: answered with 8000 (FR-020).

## Requirements _(mandatory)_

### Functional Requirements

**WebSocket through the host**

- **FR-001**: An extension MUST be able to open a WebSocket connection to a `ws://` or `wss://` address through the
  host. The result is a handle that belongs to the opening frame. The extension MAY offer sub-protocols and MAY set
  request headers on the handshake, under the rule of HTTP requests: headers the connection owns (`Host`, `Upgrade`,
  `Connection`, `Sec-WebSocket-*`, `Content-Length`, and the others `web.rs` fixes) are the host's, and `Origin` is not
  settable.
- **FR-002**: Opening MUST need a `web` permission with the action `connect` for the address, matched with the same
  target forms as HTTP (`schema://host[:port]/path*`, `*.domain`, a domain, `*`). `ws` is matched as `http` and `wss`
  as `https`. A missing permission MUST raise the permission question as for HTTP, and the extension repeats the call.
  The action `*` (any HTTP method) MUST NOT include `connect`.
- **FR-003**: The host MUST follow redirects of the handshake itself, at most as many as for HTTP, and MUST check every
  target with the rules of FR-002 and of the loopback requirements (FR-011 to FR-015). `Authorization`, `Cookie` and
  `Proxy-Authorization` MUST be dropped when the origin changes.
- **FR-004**: An open connection MUST carry text and binary messages in both directions, in order, as the standard
  defines. Received messages MUST reach the owning frame as events that carry the handle, the kind (text or binary) and
  the payload; a close MUST reach it as an event with the code and reason; a failure as an event with a message that
  contains no address.
- **FR-005**: The host MUST answer the protocol's ping frames. A connection on which nothing is sent MUST NOT be closed
  for that alone; the only idle rules are FR-022 (a window the frame does not acknowledge) and FR-023 (a peer that
  does not answer).
- **FR-006**: The extension MUST be able to close a connection with a code and reason, and the host MUST complete the
  closing handshake with a bounded wait.

**Flow control and bounds**

- **FR-007**: Received messages MUST be delivered under the flow control of `shell:output`: the SDK acknowledges
  delivered messages; the host stops reading from the connection while a frame has 32 unacknowledged messages or 4 MiB
  of them, and resumes only when the frame acknowledges; an acknowledgement above what was sent is capped. Two rules of
  `shell` are **not** taken over, because they let output past the window: "a frame that never acknowledges is not
  waited for" and the 2 s stall rule. A connection whose frame does not acknowledge simply waits (memory stays bounded,
  SC-004) until the frame ends, the server gives up, or FR-022 closes it.
- **FR-008**: The host MUST bound, with fixed defaults for this phase (values in Assumptions): the number of open
  connections per extension and per host, the size of one message in either direction, the number of messages waiting
  to be sent per connection, and the time of the handshake. Exceeding one MUST fail with the limit error (7000) or, for a
  received message over the size, close the connection with the standard close code and tell the extension.
- **FR-009**: A connection MUST belong to the frame that opened it. A call that names another frame's handle, or one of
  another extension, MUST find nothing, with the answer a missing handle gives.

**Lifetime**

- **FR-010**: A connection MUST end with the frame (tab closed, page loaded anew), the extension (deactivated,
  removed, development extension unloaded), the withdrawal of the `connect` grant it was opened under, and the vault
  (locked, closed, logged out). After the end no event for it MUST reach any frame. A connection that is still opening
  is covered too: it takes its place in the registry, with its owner and its cancellation, before the handshake starts;
  an end event cancels the handshake, and the host checks the grant again before it hands the handle to the frame, so a
  grant withdrawn during the handshake never yields a connection.

**Idle connections**

- **FR-022**: When the window of FR-007 is full and no acknowledgement for the connection has arrived for 60 s, the
  host MUST close the connection: the frame hears `web:socket-error` with the reason `timed_out` and then
  `web:socket-close` with the code 1001 and the reason `idle`, and the peer gets a close frame with the same code. An
  acknowledgement, even one that does not free enough room yet, starts the 60 s anew. Without a full window the rule
  does not apply.
- **FR-023**: While a connection is open the host MUST send a ping every 30 s, and MUST close the connection when
  nothing has come from the peer for 60 s, a pong or any other frame being a sign of life: the frame hears
  `web:socket-error` with the reason `timed_out` and then `web:socket-close` with the code 1006. The 60 s run only while
  the host reads; while it waits for room in the window, FR-022 applies instead.

**Loopback and local network**

- **FR-011**: Addresses MUST be classified by the address the host would connect to, not by its spelling, into three
  classes. _Loopback_: the IPv4 range `127.0.0.0/8` in every notation (dotted, short, decimal, octal, hexadecimal),
  `::1`, the unspecified addresses `0.0.0.0/8` and `::` (a connection to them reaches this device), IPv4-mapped forms
  (`::ffff:a.b.c.d`) of those, and `localhost` with or without a trailing dot and any name in `.localhost` (these names
  are connected to `127.0.0.1` and `::1` directly and never sent to a resolver). _Local network_: `10.0.0.0/8`,
  `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `100.64.0.0/10`, `fc00::/7`, `fe80::/10`, `fec0::/10`, and
  IPv4-mapped forms of those. An address that a translator carries to an IPv4 address elsewhere (NAT64
  `64:ff9b::/96`, the IPv4-compatible form) is not on this computer: it is classed by the IPv4 address it carries, but
  an embedded loopback or unspecified address counts as _local network_, never as loopback. _Public_: everything else.
- **FR-012**: A request or connection whose target is in the loopback class or the local-network class MUST need a `web`
  grant of that class: a grant that the person gave for exactly that class (the dialog names it) or that the manifest
  declares with it. For loopback the grant's target names a loopback host (`http`/`https`/`ws`/`wss` on `127.0.0.1`,
  `localhost` or `[::1]`) or a name that carries the class marker (a name that resolves to loopback); for the local
  network it names an address or a name, and the stored grant records the class. Either may name a port or all ports,
  and the action asked (a method, or `connect`) MUST be covered. The loopback hosts `127.0.0.1`, `localhost` and `[::1]`
  are one set: a grant for one spelling covers the others, with scheme, port and path still compared. A grant of one class never covers the other, and neither
  covers a public address.
- **FR-013**: The host MUST resolve a name itself, classify the address it would connect to (FR-011), check it against
  FR-012, and connect to that checked address, so a second answer for the same name is never used. This MUST hold for
  HTTP requests, WebSocket handshakes and each redirect, and no system proxy may sit between the host and the checked
  address (a proxy resolves the name itself). The host MUST NOT resolve a name for which no grant of any class allows
  the action, host, port and path: the question comes first, because a lookup of an extension-chosen name is a channel
  to the name's owner. A row that denies does not count as a match: a name that only denials mention (a refused `GET *`,
  a refused loopback row) is not resolved either, and is answered as the public class (the denial, or the question).
  The host resolves a name only once some grant of the extension could allow it for some class; a denial for a class the
  name reaches after the lookup (for example loopback) still refuses that answer when an allowing row opened the lookup.
- **FR-014**: The target `*` and domain targets MUST NOT cover the loopback class or the local-network class. This
  MUST also hold for grants stored before this feature: the rule is evaluated when a request is made, not when a grant
  is given, so no migration of stored grants is needed. An extension that reached a local program or a device in the
  local network through such a grant asks again, with the question of FR-016.
- **FR-015**: The host MUST refuse every port it listens on itself (the browser bridge, the local media
  server, the MCP server, and any service added later), for HTTP and for `connect`, whatever grant the extension holds,
  the form with all ports included. A port counts for every loopback spelling, and for a local-network address too
  when the host bound that listener to a non-loopback address (so the device's own network address does not reach it). That holds for every address of one of the device's own interfaces, also a public one (a global IPv6 address of the device): it counts like a local-network address. The refusal MUST NOT depend on a list that each new service has to join: the host
  decides from the sockets it has open. The refusal answers like a refused loopback address (FR-021) and tells the
  extension nothing about which service is there. A listener that starts between the check and the
  connect is covered in part: after the connection is made, a peer address whose port is one of the host's own is
  refused and its answer is discarded unread (no redirect is followed), but the request itself has then reached that
  service, which is expected to authenticate its own callers; closing that gap would need a check inside the connector.

**Dialogs and scope**

- **FR-016**: The install dialog and the runtime question MUST mark a loopback target with a warning that names it as a
  program on this computer which the host does not control, and a local-network target with a warning that names it as
  a device in the person's network which the host does not control, each in the prominence of a warning triangle like
  the action `*`. The form with all ports MUST say that any program on this computer (or any service on that device) is
  reachable. A `ws://` target MUST show its unencrypted scheme.
- **FR-017**: A loopback grant or a local-network grant MUST be remembered only on the device where it was given, like
  the `shell` grant
  (`deviceScoped`); it MUST NOT travel with a synced vault. Other `web` grants keep their vault-wide scope. Settings
  (category "Extensions") MUST list such a grant with its class and its device, and withdrawing it MUST follow FR-010.

**Contracts, platforms, compatibility**

- **FR-018**: The change MUST be written into the contracts of spec 017 (`permissions.md`: the action `connect`, the
  loopback class, its scope and its dialog; `bridge.md`: the calls and events of a connection; error codes) and covered
  by the bridge contract test (spec 017 FR-009). Spec 017 US8 scenario 3 stays as it is and gains a sentence that a
  connection the host holds is not a connection past it.
- **FR-019**: The matching API MUST exist in the extension SDK (the `vault-sdk` repository), and a host without this
  feature MUST answer the new calls with "not supported" (8000) so an SDK can detect it. WebSocket MUST work on every
  platform where `web` works; loopback grants MUST be evaluated on every platform (a program on the same device is
  reachable on a phone too); nothing in this spec makes a platform a "desktop only" case.
- **FR-020**: The WebAssembly backend of spec 110 MUST NOT get the WebSocket calls: an invocation is stateless, has one
  call and one answer and no events, so it cannot hold a connection. The calls answer "not supported" (8000) from a
  backend. This is an exception to the parity of spec 110's amendment (2026-12-12) and MUST be written into spec 110's
  contract and into the contracts of FR-018. The loopback rule of FR-011 to FR-015 applies to a backend's HTTP requests
  exactly as to a frame's, because both go through the same dispatch.
- **FR-021**: A failed open MUST report a reason class (denied, refused address, handshake failed, timed out, limit) in
  the error, without echoing addresses beyond what the extension itself passed, and the tests MUST name what they saw
  (the status of the handshake, the address class, the close code) so a CI failure can be read without a rerun.

### Key Entities

- **WebSocket connection**: one connection held by the host for one frame of one extension. Attributes: handle, owning
  frame, address as the extension gave it, the address checked and connected to, sub-protocol, counters of sent and
  unacknowledged messages, state (opening, open, closing, closed).
- **`connect` action**: an action of the `web` kind; the permission to hold a connection to an address.
- **Address class**: public, loopback (the same device) or local network (a device in the person's network). The last two
  are target forms of the `web` kind, each with its own warning, its
  own device scope and an optional port.
- **Class grant**: a stored `web` permission of the class loopback or local network; remembered per device.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A test extension exchanges 10,000 text and binary messages in both directions over one connection with a
  local echo server, in order, with no loss and no duplicate, on every platform the contract tests run on.
- **SC-002**: With no `connect` grant, no connection reaches the server in any of the paths in US1 and US2 (0 of N); the
  permission question appears once for the same extension, action and target.
- **SC-003**: Every variant of US3 (resolved name, redirect, changing answer, the spellings in scenario 5, the same for the
  local network) is refused when only a grant of another class exists, and allowed when a grant of the right class covers
  it: 100% of the test cases. Every port on which the host listens is refused
  under every grant, the form with all ports included: 100% of the test cases.
- **SC-004**: Against a flooding server and a frame that acknowledges slowly, then never, the host holds at most the
  window (32 messages and 4 MiB) per connection, and the total for one extension stays under the
  product of its connection limit and that window; a frame that never acknowledges loses the connection after 60 s.
- **SC-005**: For each end event of US5, the server side sees the connection closed within 2 seconds, and no event
  reaches a frame afterwards.
- **SC-006**: A test extension that starts a local server through `shell` and talks HTTP and WebSocket to it on loopback
  works after the person has approved one install dialog that lists the `shell` program and the loopback target with its
  actions (the HTTP methods used and `connect`), and that dialog shows both warnings. Without a manifest declaration
  the host asks once per action and target at run time, each question with its warning.
- **SC-007**: The bridge contract test covers every new call and event; a host without the feature answers each with
  8000 in the test.

## Assumptions

- Installed extensions that relied on a `*` or a domain grant to reach a local program or a device in the local network
  (a NAS, a router) will ask again after the update;
  that is the intended effect of FR-014, and the release notes say so.
- A stored vault-wide grant whose target is an IP literal or `localhost` (`http://127.0.0.1:9000/*`, `http://192.168.1.5/*`)
  has a class and is therefore device-scoped from this feature on; as a vault-wide row it counts nowhere (plan R5), and
  each device asks again. The release notes say so as well.
- Rollback: a host from before this feature does not understand the class marker; per spec 017 FR-022 it ignores such
  a row. An _allow_ of a class target is then absent (safe). A remembered _denial_ of a class target is not applied by
  the older host on that device, which falls back to its name-based rules (the behaviour that exists today). This is
  accepted and stated in the release notes; no downgrade procedure is built.
- The action `*` of `web` keeps its meaning (any HTTP method) and does not grow to include `connect`. Extensions that
  hold `*` today gain no WebSocket. Extensions that need one declare `connect`.
- Initial defaults for this phase, fixed in the host like spec 110's limits and adjustable in the plan: 8 open
  connections per extension, 64 per host, 256 KiB per message in either direction (a binary message travels base64-coded
  over the bridge, a third larger), 32 waiting messages per connection to send, 30 s for a handshake (the extension's
  run-time limit applies if lower). The flow-control window is 32 unacknowledged messages and also 4 MiB of them,
  whichever is reached first (plan, research R6). A full window that is not acknowledged for 60 s, and a peer that sends
  nothing for 60 s despite a ping every 30 s, end a connection (FR-022, FR-023).
- The host sends no `Origin` header on the handshake (it is not a browser). A server that refuses a handshake for that
  reason is a limit of this version; the plan may add an `origin` option under the loopback and `connect` rules.
- Android 17's local-network permission (spec 106) concerns the operating system; this host check is separate and runs
  before it. A request the operating system refuses still fails after the host allowed it.
- A local-network grant is device-scoped like a loopback grant, although a home network may be shared by several of the
  person's devices: an address such as `192.168.1.20` names a different machine on another network, so a grant given at
  home must not follow the vault to a café.
- A connection that is open when the device goes to sleep or loses the network is not resumed; the extension is told
  the connection closed and reconnects. The host does not reconnect.
- Compression extensions of the protocol (`permessage-deflate`) are negotiated by the host's library as it sees fit;
  the extension does not control them.
- The first consumer is an extension around a local T3 Code server. This spec builds none of it: no IDE tab, no proxy
  that serves the server's UI under the extension's origin (the server forbids framing; whether a reverse proxy or a
  host window answers that is a separate note), no packaging of the program.
- Extension authors state in the extension's description which program the person must install; an extension with the
  `shell` permission may install it on a desktop. Neither is checked by the host.
