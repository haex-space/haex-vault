# Implementation Plan: WebSocket and loopback targets for the `web` permission

**Branch**: `docs/123-extension-websocket-loopback` | **Date**: 2026-12-17 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/123-extension-websocket-loopback/spec.md`

## Summary

An extension gets a WebSocket that the host holds (a new action `connect` on the existing `web` permission, the same
targets as HTTP, the flow control of `shell:output`), and the host stops treating a program on the person's computer or
a device in their network like any website. Addresses are classified by what the host would connect to (`loopback`,
`local network`, `public`); a class is reachable only through a grant of that class, which is remembered per device,
warned about in the dialogs, and never covers the host's own listening ports. Stored `*` and domain grants lose their
accidental reach into both classes without a migration.

The work is mostly extension of what exists: the permission evaluator, `web.rs`'s redirect and header rules, the shell's
`Flow`, the place classifier of `model_jobs`, mail's TLS configuration, the allowlist/backend lists. New code is the
connection task and its registry, the address check with its resolver, the host-listener registry and one small UI
component. The decisions are in [research.md](research.md) (R1-R14).

## Technical Context

**Language/Version**: Rust (the repository's toolchain, edition as in `src-tauri/Cargo.toml`); TypeScript and Vue 3
(Nuxt) for the dialogs; TypeScript for the SDK (vault-sdk repository).

**Primary Dependencies**: `tokio`, `tokio-tungstenite` 0.28 (`handshake`), `tokio-rustls` 0.26 (`ring`),
`rustls-platform-verifier` 0.7, `reqwest` 0.13, `url`, `ts-rs` (bindings). **No new dependency.**

**Storage**: none new. Permissions stay rows of the existing table; the class is part of the `target` text (R4).

**Testing**: `cargo test -p haex` targeted (never the whole suite; `-j 4`), `node --test scripts/check-*.ts` groups,
`pnpm typecheck`. Tests name what they saw (class, handshake status, close code, unacknowledged count).

**Target Platform**: all the app's platforms. WebSocket and the class rules are platform-independent code with no
`cfg`; loopback servers are in practice a desktop thing and `shell` stays desktop-only (8001 on mobile, unchanged).
iOS is out of CI per the standing decision; nothing here blocks it.

**Project Type**: desktop and mobile app (Tauri 2 + Nuxt), with a sibling SDK repository.

**Performance Goals**: a handshake within the extension's run-time limit (30 s default); steady throughput limited by
the acknowledged window, not by the host; no measurable cost to plain HTTP requests beyond one resolution and one
cached client lookup.

**Constraints**: a source file stays under the repository's 500-line limit (`web.rs` is at 452 and `permissions/target.rs`
at 413, so the new code goes in new files, see Project Structure); host memory per connection bounded by 32 messages and
4 MiB; no unbounded queue anywhere; no change to the frame's CSP.

**Scale/Scope**: 8 connections per extension, 64 per host. About 10 new files in `src-tauri`, edits in about 25.

## Constitution Check

Gate, from `.specify/memory/constitution.md` v1.4.0 and `.spaex/constitution.md`:

| Principle                                                                                      | Status                                                                                                                                                                                             |
| ---------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| I No secrets in git                                                                            | Pass. The feature stores no secret; a handshake `Authorization` header lives in memory for the call only.                                                                                          |
| II No local absolute paths                                                                     | Pass. All paths in the spec, plan and contracts are repository-relative.                                                                                                                           |
| III Project identity                                                                           | Not touched.                                                                                                                                                                                       |
| IV, V Pinned revisions, opt-in sources                                                         | Pass. No new external source. The vault-sdk change is its own PR and release; `haex-bundle`'s pin is not changed.                                                                                  |
| VI Self-modifying instructions review-gated                                                    | Pass. Spec and plan go through a PR; no instruction file is rewritten in place.                                                                                                                    |
| VII Relay unavailability                                                                       | Not touched.                                                                                                                                                                                       |
| VIII No concealment                                                                            | Pass.                                                                                                                                                                                              |
| ADRs for decisions that affect these principles                                                | None of the principles is affected; the decisions here are design decisions of spec 017's permission model and stay in this feature's research. ADR-0030 is untouched (no native code in bundles). |
| Conventional commits; PR to `main`; no squash                                                  | Pass; the delivery plan below is a stack of PRs.                                                                                                                                                   |
| Phasing discipline                                                                             | Pass. It builds on spec 017 (delivered). Spec 110 is still a draft; this feature adds only an exception line to its contract and does not need it built.                                           |
| `haex-vault-ui-feedback` rule (errors as toast, no success lines, wrong input under the field) | Pass. The feature adds no toast, success line or form; the only UI is the permission question.                                                                                                     |
| One implementation per rule                                                                    | Pass for the new rule (one classifier, one flow-control, one bind function); the older duplicate classifiers are listed under Deferred.                                                            |
| Every device and OS                                                                            | Pass. No platform branch in the new code. Phone behaviour is in quickstart M8.                                                                                                                     |

Post-design re-check (after Phase 1): unchanged; no violation to justify.

## Reuse

Matched against `main` at `d31282ea6` (paths relative to `src-tauri/src/` unless they start with `src/`, `scripts/` or
name another repository).

### Reused as it is

| Piece                                                                                                                                                                                         | Location                                                            | Used for                                                                                                                                            |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `evaluate`, `Decision`, `Permission::applies_to`, `candidates`                                                                                                                                | `extensions/permissions/evaluate.rs`, `model.rs:304`, `store.rs:98` | The decision for `connect` and for the class grants; no new evaluator. A denial still wins over a grant.                                            |
| `Action::covers`                                                                                                                                                                              | `extensions/permissions/model.rs:195`                               | `AnyMethod` covers only `Method(_)`, so `*` does not include `connect` (FR-002) with no change.                                                     |
| `emit_to_frames_counted`                                                                                                                                                                      | `extensions/bridge/events.rs:29`                                    | Not reused for delivery (events go to one frame, see Extended), but its "count before it goes out" rule is the rule the connection counter follows. |
| `FIXED_HEADERS`, `CREDENTIAL_HEADERS`, `MAX_REDIRECTS`, `parse_headers`, `prompt_target`, `limits_of` (run time only; the socket bounds are constants in `sockets/limits.rs`, as in spec 110) | `extensions/web.rs:31-62,172`, `extensions/sql/exec.rs`             | The handshake follows the HTTP rules for headers, redirects and run-time limits (FR-001, FR-003). Made `pub(crate)`, not copied.                    |
| `Asks`, `BridgeError::with_details(...).asking(...)`                                                                                                                                          | `extensions/error.rs` (used in `shell/mod.rs:73`)                   | The 1004 answer with `{resourceType, action, target}` for `connect`.                                                                                |
| `NOT_FOR_BACKENDS`                                                                                                                                                                            | `extensions/bridge/backend_methods.rs:26`                           | FR-020: the new methods go on this list, with its test; the contract table gets the same row.                                                       |
| `CallContext`, `Method`, `all_methods`, `blocking::block_on`                                                                                                                                  | `extensions/bridge/dispatch.rs`, `allowlist.rs`                     | Registration of the new methods as one more table, like `allowlist/mail.rs` and `allowlist/storage.rs`.                                             |
| `ChildRegistry` / the vault's close hook                                                                                                                                                      | `vault_gate`, `extensions/host.rs:206`                              | Connections end with the vault (FR-010).                                                                                                            |
| `tokio-tungstenite` 0.28 (`handshake`), `tokio-rustls` 0.26, `rustls-platform-verifier` 0.7                                                                                                   | `Cargo.toml:203,370,371`                                            | Outbound WebSocket over a stream the host opened itself; no new dependency (the `handshake` feature gives `client_async`).                          |
| `haex-bundle` manifest check                                                                                                                                                                  | vault-sdk `crates/haex-bundle/src/verify.rs:266`                    | It only requires `permissions` to be an object; `connect` and the class targets need no change in the bundle crate.                                 |

### Extended

| Piece                                                                | Location                                                                                                                                                                     | Gains                                                                                                                                                                                                                                                                                                                                                                                                                           | Callers touched                                                                                                                                                                                                                                                                                                             |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Action::parse`                                                      | `extensions/permissions/model.rs:141`                                                                                                                                        | Arm `(K::Web, "connect") => Connect`. The variant `Connect` exists already (spec 057, `Peers`); its doc comment gets the second use.                                                                                                                                                                                                                                                                                            | `Permission::from_row`, `manifest_map`, settings write path. Peers rows unchanged.                                                                                                                                                                                                                                          |
| `WebRequest::parse`, `parse_url`                                     | `extensions/permissions/target.rs:143`, `extensions/web.rs:149`                                                                                                              | Accepts `ws`/`wss` and maps them to `http`/`https` for matching (FR-002); the scheme the extension gave is kept for the dialog (`ws://` shown unencrypted).                                                                                                                                                                                                                                                                     | `web::fetch` keeps its `http`/`https`-only check by calling the old function; the WebSocket path calls the new one.                                                                                                                                                                                                         |
| `web::check` / `decide`                                              | `extensions/web.rs:98-135`                                                                                                                                                   | Take an `Action` instead of a `&Method`, so `Method(..)` and `Connect` share one decision and one 1002/1004 answer.                                                                                                                                                                                                                                                                                                             | `web::fetch`, redirect loop, `web_tests.rs`.                                                                                                                                                                                                                                                                                |
| Address classification: `of_ip`                                      | `model_jobs/place.rs:63`                                                                                                                                                     | Moved to a shared module `net_class` (`AddressClass { Loopback, LocalNetwork, Public }`), plus the NAT64 prefix (`64:ff9b::/96`, from `remote_storage/address.rs:60`) and the IPv4-compatible form. `place.rs` maps `AddressClass` to `Place` and keeps its name heuristics (`of_name`) for display.                                                                                                                            | `model_jobs/place.rs` only. Result is the same for every input it had, except a NAT64 or IPv4-compatible address that embeds a private or loopback IPv4: `Cloud` before, `Network` now (stricter, never looser; an embedded loopback is `LocalNetwork`, never `ThisDevice`, research R3).                                   |
| `Flow` (counting, `WINDOW`, `STALL`, `acknowledge`, `forget`, `end`) | `extensions/shell/flow.rs:28`                                                                                                                                                | Moved to `extensions/flow.rs` (`pub(crate)`), unchanged for the shell, a byte window beside the message window (the shell passes 0 bytes and keeps its behaviour), a strict mode for connections (no stall rule, no "never acknowledged" relaxation: the window is never bypassed), and an async `wait_for_room_async` (a `tokio::sync::Notify` instead of the `Condvar`) because the WebSocket reader is a task, not a thread. | `shell/session.rs`, `shell/mod.rs`, `flow_tests.rs`, `flow_test_support.rs` (moved with it). Shell behaviour unchanged.                                                                                                                                                                                                     |
| `emit_to_frames` family                                              | `extensions/bridge/events.rs:17`                                                                                                                                             | `emit_to_frame(frame, ...)`: one frame, because a connection belongs to one frame (FR-009).                                                                                                                                                                                                                                                                                                                                     | None; additive.                                                                                                                                                                                                                                                                                                             |
| `PermissionKind::is_device_scoped`, `scope_on`, `fits`               | `extensions/permissions/model.rs:90-105`                                                                                                                                     | Today a function of the kind alone. Becomes a function of kind and target (`scope_for(kind, target, device)`): `web` with a loopback or local-network target is device-scoped.                                                                                                                                                                                                                                                  | `commands/permissions.rs:60,79,190` (`set`, `record`), `bridge/permissions.rs:154` (the question's `deviceScoped`), `store.rs:109` (`candidates`: a vault-wide allow of a class target counts nowhere, like the old vault-wide shell rows), `registry/declared_view.rs:19` (install view), `registry/install_tests.rs:184`. |
| `web.rs` client                                                      | `extensions/web.rs:61` (`client()`)                                                                                                                                          | A per-address client (research R2): the host resolves the name itself (only after a grant covers the name), classifies each address, keeps those of the classes the request's grants cover, and builds (or reuses) a `reqwest::Client` with `resolve_to_addrs(host, kept)` and `.no_proxy()`, so the connection goes to the checked address (FR-013). IP literals are classified by the check before the request.               | `web::fetch` and the redirect loop. The shared `client()` is replaced; there is no second lookup.                                                                                                                                                                                                                           |
| `mail::tls_config` / `tls`                                           | `extensions/mail/connect.rs:69-96`                                                                                                                                           | `pub(crate)`: the same TLS configuration (ring + platform verifier) for `wss://`.                                                                                                                                                                                                                                                                                                                                               | `mail/connect.rs` callers unchanged.                                                                                                                                                                                                                                                                                        |
| Permission questions, install view                                   | `src/components/extensions/PermissionRequestDialog.vue:149`, `InstallDialog.vue`, `PermissionSummary.vue`, `PermissionGroup.vue`, `src/lib/extensions/permissionScope.ts:29` | A class warning (like `shellWarning`), the warning triangle for a class target (like `isEveryAction`), the unencrypted `ws://` hint, the per-device marker for a class grant.                                                                                                                                                                                                                                                   | Shell and `*` rendering unchanged.                                                                                                                                                                                                                                                                                          |
| Close, reload, withdraw hooks                                        | `extensions/commands/frames.rs:128,150`, `commands/manage.rs:74,123`, `registry/lifecycle.rs:148`, `commands/permissions.rs` (`end_revoked_watches`)                         | A `host.sockets` state beside `host.shells`: ends with the frame, the extension, the withdrawn grant, the vault.                                                                                                                                                                                                                                                                                                                | The functions above call one more `end_*`.                                                                                                                                                                                                                                                                                  |
| Extension SDK                                                        | vault-sdk `src/api/shell.ts:53-90`, `src/commands/web.ts`                                                                                                                    | `client.web.socket` with the same acknowledge-after-listeners rule as `shell:output`.                                                                                                                                                                                                                                                                                                                                           | vault-sdk only; separate repository and release.                                                                                                                                                                                                                                                                            |
| Contracts                                                            | `specs/017-extension-host/contracts/permissions.md`, `bridge.md`, spec 110's `contracts/bridge-backend.md`                                                                   | The action `connect` on `web`, the classes, the scope, the dialog, the calls and events, the backend exception.                                                                                                                                                                                                                                                                                                                 | Docs.                                                                                                                                                                                                                                                                                                                       |

### New

| Piece                             | What it is                                                                                                                                                                               | Looked at, and why it cannot be extended                                                                                                                                                                                                                                                                                                             | File                                                                                                                                                                 |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| WebSocket connections             | One connection held by the host: open, send, close, receive loop, close handshake, ping.                                                                                                 | `tokio_tungstenite` is used only as a server (`browser_bridge/connection.rs:66`) and as a plain test client (`bin/e2e_bridge_client.rs:97`); `nostr-sdk` owns its own sockets. No outbound, permission-gated client exists.                                                                                                                          | `extensions/sockets/mod.rs`, `connection.rs`, `registry.rs` (state `SocketState`, per frame)                                                                         |
| Bridge methods and events         | `extension_web_socket_open`, `_send`, `_ack`, `_close`; events `web:socket-message`, `web:socket-close`, `web:socket-error`.                                                             | The `shell` family is the model; it carries PTY semantics and cannot be reused.                                                                                                                                                                                                                                                                      | `extensions/sockets/methods.rs`, `allowlist/sockets.rs`                                                                                                              |
| Own-listener registry             | `host_listeners::bind_tcp(addr)` binds, records the bound port and whether the bind is loopback-only in a process-wide set and removes it on drop; `is_own(class, port)` answers FR-015. | Four sites bind a TCP listener on loopback (`browser_bridge/server.rs:73,86`, `files/media/server.rs:52`, `mcp_server/http.rs:49,52`; `platform_probe.rs:122` for a probe). None records its address. The per-OS alternative (reading the process's open sockets) is rejected: Android 10+ hides `/proc/net/tcp`, macOS and Windows need other APIs. | `host_listeners.rs`; the four sites call it; `scripts/check-host-listeners.ts` fails CI on a bare `TcpListener::bind` outside it (as the repo's other `check-*.ts`). |
| Class grants and their question   | Target forms and the stored class for the local network; the question text.                                                                                                              | `Target` has no class (`permissions/target.rs:16`); a `lan+` marker needs its own parse and display.                                                                                                                                                                                                                                                 | `extensions/permissions/target.rs` (extended), `extensions/permissions/address_grant.rs` (new: parse of the marker, `covers(class, address)`)                        |
| Address-class check for a request | `check_address(grants, class, action)` called by `fetch`, the redirect loop and `open`.                                                                                                  | `web::check` decides on the name only.                                                                                                                                                                                                                                                                                                               | `extensions/web_address.rs`                                                                                                                                          |
| Test echo/flood server            | A local WebSocket test server with floods, close codes, redirects.                                                                                                                       | `mail/test_server.rs` and `chat/peer/files/test_server.rs` serve other protocols.                                                                                                                                                                                                                                                                    | `extensions/sockets/test_support.rs`                                                                                                                                 |
| Settings row                      | Class and device shown in "Extensions".                                                                                                                                                  | `ExtensionPermissionsView.vue` lists by kind only.                                                                                                                                                                                                                                                                                                   | `src/components/settings/extensions/...` (extended there if it lists the scope; see tasks)                                                                           |

### Placement and size

- `extensions/web.rs` is 452 lines and must not grow past the file-size limit: the address check and the resolver go
  to `extensions/web_address.rs`; only the `Action` parameter change stays in `web.rs`.
- `extensions/permissions/target.rs` is 413 lines: the class marker parse goes to the new `address_grant.rs`.
- The socket code is a new directory `extensions/sockets/`, split by responsibility from the start.

### Candidates looked at and left alone

- `remote_storage/address.rs`, `sync/connections.rs`, `sync/link/address_classes.rs`, `mail/mod.rs:91`,
  `marketplace/store.rs:113`, `mcp_server/oauth.rs:109`: each classifies addresses for its own purpose (forbid sets,
  counts, "is this the device", plain http allowed). Their outputs differ from the three classes here, so they stay;
  folding them into `net_class` is a separate follow-up (one rule, one implementation), listed in the plan's Deferred.
- `navigation_guard.rs` and `extensions/dev.rs` `LOOPBACK`: decide where the app's own window may go; a different rule.

## UI Building Blocks

`DESIGN.md` (read at `d31282ea6`, "Extends: none") lists no component for permission questions, the install dialog or
the settings view of extension permissions. It does not forbid or decide anything this feature needs; the precedent is
the shell warning in `PermissionRequestDialog.vue` and the wildcard triangle in `PermissionGroup.vue`, which this
feature follows. All text goes in `src/i18n/locales/de.json` and `en.json` (DESIGN.md §7). Whether a target is loopback
or local network is decided once, in Rust (`net_class`), and arrives in the UI as a field of the existing events and
views; the UI never classifies an address itself.

### Reused as it is

- The dialog shells and the "remember" checkbox (`ShadcnCheckbox`, `data-testid="extension-permission-remember"`) in
  `src/components/extensions/PermissionRequestDialog.vue` and `InstallDialog.vue`.
- The warning colour token `text-warning` and the triangle in `src/components/extensions/PermissionGroup.vue`.
- The per-device marker of a permission row in `InstallDialog.vue:332` (`permission.deviceScoped`); Rust now sets it
  for class grants too, so the marker needs no change.
- The "Verweigern"/cancel/close behaviour of the question (closing cancels, never denies).
- Feedback: no new toast, loading or empty state. A refused address is an error returned to the extension, not shown to
  the person; the question (1004) is the only UI the feature raises.

### Extended

| Component                 | Path                                                                                                                                        | Gains                                                                                                                                                                                                                                                                                      | Callers touched                                             |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| `PermissionSummary`       | `src/components/extensions/PermissionSummary.vue`                                                                                           | A class label beside the target for loopback ("a program on this computer") and local network ("a device in your network"), the all-ports form spelled out, and the scheme `ws://` shown as unencrypted. Marked in `text-warning` with the triangle, never by colour alone (DESIGN.md §7). | Install dialog, question, settings (all already render it). |
| `PermissionGroup`         | `src/components/extensions/PermissionGroup.vue`                                                                                             | The triangle when the group holds a class target, not only a wildcard: prop `wildcard` becomes `warn` (one boolean the caller computes).                                                                                                                                                   | `InstallDialog.vue`, settings view.                         |
| `PermissionRequestDialog` | `src/components/extensions/PermissionRequestDialog.vue:149`                                                                                 | Shows `PermissionWarning` for a class target (and for the shell, replacing the inline paragraph).                                                                                                                                                                                          | Mounted once; no other caller.                              |
| `permissionScope`         | `src/lib/extensions/permissionScope.ts:29`                                                                                                  | `isEveryAction` stays; a helper `warnsFor(kind, action, addressClass)` replaces the two separate checks the components make.                                                                                                                                                               | The three components above.                                 |
| Bindings                  | `src/types/bindings/PermissionRequestEvent.ts`, `DeclaredPermissionView.ts` (generated by `ts-rs` from `prompts.rs` and `declared_view.rs`) | A field `addressClass` (`"loopback"`, `"localNetwork"` or null) and `allPorts: boolean`.                                                                                                                                                                                                   | Regenerated; not edited by hand.                            |
| Settings view             | `src/components/settings/**/ExtensionPermissionsView.vue` (path confirmed in tasks)                                                         | Shows the class and the device of a class grant; withdrawing uses the existing control.                                                                                                                                                                                                    | None.                                                       |

### New

| Component           | Why nothing existing covers it                                                                                                                                                                                                                                                                                             | Lives in                                          | Line added to `DESIGN.md` §4                                                                                                                                                                                        |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `PermissionWarning` | The shell warning is an inline `<p role="alert" class="bg-destructive/10 ...">` in the dialog; this feature needs the same box for two more cases (loopback, local network, and a stronger variant for all ports). A third copy of the markup in the dialog, a fourth in the install dialog, is what DESIGN.md §7 forbids. | `src/components/extensions/PermissionWarning.vue` | `PermissionWarning` , "A caution about what a permission lets an extension reach (programs on this device, a program on this computer, a device in the network)", variants: `caution`, `danger` (all ports, shell). |

Order for the tasks: `permissionScope.ts` and the `DESIGN.md` line first, then `PermissionWarning`, then the extended
components, then the locale strings, then the bindings regeneration (it follows the Rust change), then the pages that
use them.

## Project Structure

### Documentation (this feature)

```text
specs/123-extension-websocket-loopback/
├── spec.md
├── plan.md            # this file
├── research.md        # R1-R14
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── bridge-methods.md      # goes into spec 017 contracts/bridge.md
│   ├── permissions-delta.md   # goes into spec 017 contracts/permissions.md
│   └── sdk-api.md             # vault-sdk surface
├── checklists/requirements.md
└── tasks.md           # /speckit-tasks
```

### Source code

```text
src-tauri/src/
├── net_class.rs                       # NEW  AddressClass, of_ip, of_host_name (pure)
├── host_listeners.rs                  # NEW  bind_tcp, is_own
├── model_jobs/place.rs                # EDIT of_ip -> net_class
├── browser_bridge/server.rs           # EDIT bind through host_listeners
├── files/media/server.rs              # EDIT bind through host_listeners
├── mcp_server/http.rs                 # EDIT bind through host_listeners
├── platform_probe.rs                  # EDIT bind through host_listeners
└── extensions/
    ├── flow.rs                        # MOVED from shell/flow.rs; async wait, byte window
    ├── web.rs                         # EDIT Action parameter; calls web_address
    ├── web_address.rs                 # NEW  resolver, classify, client cache, check
    ├── mail/connect.rs                # EDIT tls_config/tls pub(crate)
    ├── permissions/
    │   ├── model.rs                   # EDIT parse(web, connect); scope_for; fits_target
    │   ├── target.rs                  # EDIT class on UrlPattern; PortPattern
    │   ├── address_grant.rs           # NEW  marker parse, class cover rule
    │   └── store.rs                   # EDIT candidates per target scope
    ├── bridge/
    │   ├── events.rs                  # EDIT emit_to_frame
    │   ├── permissions.rs             # EDIT deviceScoped, addressClass in the question
    │   ├── backend_methods.rs         # EDIT NOT_FOR_BACKENDS
    │   └── allowlist/sockets.rs       # NEW  the four methods
    ├── commands/{frames,manage,permissions}.rs  # EDIT end hooks
    ├── registry/{lifecycle,declared_view}.rs    # EDIT end hook, install scope/class
    ├── host.rs                        # EDIT sockets: SocketState; close_all
    └── sockets/                       # NEW
        ├── mod.rs, connection.rs, registry.rs, methods.rs, limits.rs, test_support.rs
src/                                   # Nuxt
├── components/extensions/{PermissionWarning.vue (NEW), PermissionSummary.vue,
│   PermissionGroup.vue, PermissionRequestDialog.vue, InstallDialog.vue}
├── lib/extensions/permissionScope.ts
├── i18n/locales/{de,en}.json
└── types/bindings/{PermissionRequestEvent,DeclaredPermissionView}.ts  # generated
scripts/check-host-listeners.ts        # NEW  (+ a package.json group)
DESIGN.md                              # EDIT one line
vault-sdk (other repo)                 # src/api/webSocket.ts, src/commands/web.ts
```

**Structure Decision**: the existing layout. New files only where a file would leave the 500-line limit or where a
responsibility is new; everything else extends the file that already owns the rule.

## Delivery

A stack of PRs, merged in order, each green on its own (the file-size stack rule: no stack member leaves main
red). `A` is this one.

| PR  | Content                                                                                                                                                                                                                                        | Stories                           | Depends on             |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- | ---------------------- |
| A   | This spec, plan, research, contracts, tasks                                                                                                                                                                                                    | none                              | none                   |
| B   | `net_class`, `host_listeners` (+ the four binders, the check script), `place.rs` rewired                                                                                                                                                       | foundation                        | A                      |
| C   | Class grants and the address check for HTTP: target grammar, `scope_for`, `candidates`, `web_address`, client cache, redirect loop, own-port refusal, question fields, and the minimum class warning in the question dialog (T039, T052, T053) | US3 (HTTP side), US2 (grant side) | B                      |
| D   | `Flow` moved and extended, `sockets/`, the four methods, events, hooks, backend exclusion, contract docs in spec 017 and 110                                                                                                                   | US1, US4, US5                     | C                      |
| E   | UI: `PermissionWarning` (replacing the minimum warning of C), summary, group, install dialog, settings row, i18n, `DESIGN.md`                                                                                                                  | US2 (dialogs)                     | C (fields), D optional |
| F   | vault-sdk: `client.web.socket` and its tests; release (own repository)                                                                                                                                                                         | US1 for extension authors         | D                      |
| G   | Polish: manual quickstart M1-M8, release notes line for the changed stored-grant behaviour                                                                                                                                                     | all                               | D, E, F                |

C must not ask a class question without its warning: the question dialog already shows a dedicated warning only for
`shell`, so C carries a minimum class warning (a paragraph in the existing dialog, with the two strings and the
`addressClass` field), and E replaces that paragraph by the shared component. A manifest cannot declare a class target
before E (T040), so the question is the only way to a class grant until then.

C is the security-relevant one and ships before D on purpose: the loopback hole exists today, WebSocket makes it more
attractive, and C closes it for HTTP first.

## Deferred (not in this feature)

- Folding the other address classifiers (`remote_storage/address.rs`, `sync/connections.rs`,
  `sync/link/address_classes.rs`, `mail/mod.rs:91`, `marketplace/store.rs:113`, `mcp_server/oauth.rs:109`) into
  `net_class`.
- An `origin` option for the handshake: only if quickstart M2 shows T3 Code needs it.
- Resuming a connection after sleep or network loss; the host does not reconnect.
- The reverse proxy / host window for third-party UIs, and the IDE itself.
- A downgrade procedure: an older host ignores a class row it cannot read (spec 017 FR-022), so a remembered class
  denial is not applied on that device while the older host runs (spec Assumptions); the release notes say so.
- Observability (the "Meldungen" page, spec 117) for denied or refused attempts: the error reasons are stable, so a
  later change can log them.

## Complexity Tracking

| Departure                           | Why                                                                                   | Simpler option rejected because                                                                          |
| ----------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| Per-address `reqwest::Client` cache | The only way to connect to exactly the checked address without a shared resolver (R2) | A custom `Resolve` on the shared client needs per-request grants in a place where they are not available |
| Target-dependent device scope       | The class is a property of the target (R5)                                            | A new permission kind would duplicate the web target forms and the question flow                         |
| `host_listeners` + a CI script      | FR-015 must not depend on a list each service joins (R9)                              | Per-OS socket enumeration fails on Android                                                               |
