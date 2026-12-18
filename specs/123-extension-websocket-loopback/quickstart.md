# Quickstart: validating WebSocket and loopback targets

Prerequisites: the repository's Nix dev shell (`nix develop`); cargo through it, run from `src-tauri/` (the repository
root has no `Cargo.toml`), targeted tests only (`-j 4`). `cargo test` takes one positional filter, so several filters go
after `--`. Other paths are relative to the repository root.

## Automated (per delivery)

| Delivery               | Command                                                                                            | Proves                                                                                      |
| ---------------------- | -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| B                      | `cargo test -j 4 -p haex -- net_class host_listeners place`                                        | classes, notations, NAT64 (never loopback), own ports, `place.rs` unchanged except stricter |
| C                      | `cargo test -j 4 -p haex -- web_address web_requests web_redirects permissions`                    | US3: resolved names, redirects, changing answers, scope, stored grants                      |
| D                      | `cargo test -j 4 -p haex -- sockets shell_flow flow`                                               | US1, US4, US5: messages, flood, limits, ends; the shell still passes                        |
| E                      | `pnpm check:extensions` (the group that holds the extension component checks) and `pnpm typecheck` | dialog, install view, settings rows                                                         |
| B, then every delivery | `pnpm check:host-listeners` (new group, `scripts/check-host-listeners.ts`)                         | no bare `TcpListener::bind`                                                                 |

(Exact test target names are in `tasks.md`.)

## Manual

Each uses a throwaway vault and a test extension built with the throwaway-key recipe (`haextension` test bundle).

**M1: a public service.** Install the test extension with `web` `connect` for a WebSocket echo server at a
Public-class address (a throwaway server on the internet; not a name mapped to this computer or the local network, which
would be classed loopback or local network and need that grant: that is M6); open a socket, send text and binary,
receive both, close. Expect: one permission question the first time, none the second.

**M2: T3 Code, the first consumer.** Start `t3 serve --host 127.0.0.1 --port <free> --no-browser` through the
extension's `shell` permission. Use a manifest that declares the shell program and the loopback target for that port
with its HTTP methods and `connect`: the install dialog lists both with their warnings and one approval covers them
(without a manifest the host asks once per action and target). Expect the loopback entry to show the "program on this
computer" warning and the per-device note. Fetch
`/.well-known/t3/environment` over HTTP, mint a WebSocket ticket (`/api/auth/websocket-ticket`) and open the socket.
Record: does the server accept the handshake with no `Origin`? If not, file the finding and add the `origin` option
(research R10).

**M3: a flood.** Point the test extension at a server that sends 100 000 small messages; the extension acknowledges
slowly, then never. Expect: the host's memory stays flat (the window of 32 messages and 4 MiB), the server is slowed,
the extension still closes cleanly.

**M4: ends.** With one open connection each: close the tab, reload the frame, disable the extension, remove it,
withdraw the grant in settings, lock the vault. Expect the server side sees the close within 2 s each time and no
event arrives afterwards.

**M5: stored grants.** On a vault that holds a `*` web grant and a domain grant for an extension that reached
`http://127.0.0.1:<port>/` before: after the update, the request asks again with the loopback question; the
extension's requests to public addresses are unaffected.

**M6: a name that resolves to loopback.** With a hosts-file entry (or the test resolver) mapping `app.example.test` to
`127.0.0.1` and only a domain grant: the request does not go out and the loopback question is raised (and the lookup
happens only after some grant covers the name), and with a `loopback+http://app.example.test/*` grant it
is allowed. Repeat for `192.168.x.x` and `lan+`.

**M7: the host's own ports.** With the browser bridge, the media server and the MCP server running, request each
port with an all-ports loopback grant. Expect: refused with the same text as a refused class.

**M8: platforms.** The class and scope tests run on Linux for Windows-shaped inputs (no OS calls). On a phone: a
WebSocket to a public address works; a loopback grant is accepted and device-scoped (there is no `shell` to start a
program there).
