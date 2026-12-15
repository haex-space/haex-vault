# Implementation Plan: Linking shows what it does, and survives a standby

**Branch**: `feat/106-link-transfer` | **Date**: 2026-12-02 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/106-link-transfer-resilience/spec.md`

## Summary

Four changes to the link transfer of spec 024, in the order they can land independently:

1. **Size, speed, squirrel, same progress on both devices (story 1)**: the size, speed and squirrel are frontend only. `LinkProgress` already counts the snapshot in bytes
   (`Change::wire_size`) on both sides; a shared component shows percent, "212 of 480 MB", the speed from the
   file sync's `useTransferSpeed`, and the squirrel sprite of `files/Loader.vue`.
   The main device and the new device show the same progress: the new device confirms every stored page with an
   `Applied { done }` message and the main device shows that, not what it handed to the connection
   (research R12). This is its own stage A2.
2. **Connection info (story 2), everywhere iroh is used**: one `ConnectionRegistry` fed by one iroh `EndpointHooks`
   (`after_handshake`) that both of the app's two endpoints install, so every incoming and outgoing connection (link,
   sync, file access, extension channels) is registered once, with its selected path classified as _local network_,
   _internet_ or _relay (host)_ and kept current from `Connection::path_events()`. One component, `ConnectionInfo.vue`
   (info button with popover), reads it by remote device and is placed in the link views, the own-devices list, the
   file manager's remote places and the extension peers. The two single-purpose path readings that exist today
   (`path_kinds` in `sync/endpoint.rs`, `PeerClient::route` in `files/peer/client.rs`) are replaced by the registry.
   The same code writes the timings and the reason for a relay path to the diagnostic log (spec 098), which is also
   the **measurement** that story 4 waits for.
3. **Pause and continue (story 3)**: when the connection ends before the last page, the new device keeps its
   vault and the main device keeps its `transferring` record (it exists already, with the session secret). The new
   device dials the main device again on a new ALPN `haex-link-resume/1`, proves itself with a MAC under the session
   secret, sends the vector of what it holds, and the main device serves the rest with the same `serve_pull` it uses
   today. Surviving an app restart needs the new device's passphrase once more (the vault is encrypted), so it is a
   separate stage.
4. **Same-network speed (story 4)**: the measurement of stage B found the cause on Android 17 (research R2a): the app
   does not declare `ACCESS_LOCAL_NETWORK`, so the system drops its local network traffic and every link and sync on
   one Wi-Fi runs through the iroh-Relay. Stage C2 declares the permission in the manifest, adds a
   `Permission::LocalNetwork` to the `haex-android` plugin (next to `Contacts`), asks before the first use in the
   app's own words (research R13), shows the blocked state in the connection info and writes the permission state
   into the relay reason line of the log. The speed of the transfer on a direct path is measured after that (T099).

The Android foreground service (FR-016) is not planned here: see research R9.

## Technical Context

**Language/Version**: Rust (edition of `src-tauri`), TypeScript / Vue 3 / Nuxt (as the app), iroh 1.3 (`Cargo.toml`
says `1.2`, the lock file resolves 1.3.0), postcard frames.

**Primary Dependencies**: existing only: `iroh`, `tokio`, `ts-rs` (bindings), `vue-sonner`, `vue-i18n`, `UiProgress`
of haex-ui. No new dependency.

**Storage**: one device-local table in the new vault (`link_join_resume_no_sync`), one column on the main device's
`pending_links_no_sync` (the new device's name), one marker file beside the partly filled vault. All `_no_sync`;
nothing synchronizes (data-model.md).

**Testing**: `cargo test` targeted (`-j 4`, only the sync link targets) for the protocol, the path classification
and the resume; the existing two-device harness `sync/test_support.rs` for cut-and-continue; Node checks
(`scripts/check-*.ts` style) for the pure frontend functions; e2e scenarios in the existing rig for the UI.

**Target Platform**: Linux, Windows, macOS, Android; iOS when built (behavior is the same, no service).

**Project Type**: desktop + mobile app (Tauri 2, Nuxt frontend).

**Performance Goals**: SC-001 to SC-005 of the spec; SC-004's figure is set by the measurement (research R2).

**Constraints**: no second path reading anywhere; no new inbound surface that answers a stranger with anything but a closed connection, and it is throttled like the extension channel's admission (`extensions/peers/throttle.rs`); no key material
in logs, status or info text; progress events stay throttled (a large vault must not flood the interface);
the protocol changes in place, with no compatibility with older builds (research R5).

**Scale/Scope**: vaults from empty to some GB; one link at a time per main device, several paused ones allowed.

## Constitution Check

_Gate: passes before research; re-checked after design (see the end of this section)._

| Principle (`.specify/memory/constitution.md` and `.spaex/constitution.md`)        | Check                                                                                                                                                                                                                                                     |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| No secrets in git, no local absolute paths                                        | Nothing committed but code and specs. The resume secret lives only in the encrypted vault; the marker file holds no secret (R7).                                                                                                                          |
| Relay unavailability never blocks local work                                      | A paused link only waits; it never blocks opening other vaults or using this one. The partly filled vault is not opened as an instance.                                                                                                                   |
| Worktree, topic branch, PR to `main`, Conventional Commits, no squash             | `feat/106-link-transfer` in `.worktrees/106-link-transfer`; one PR per stage below; commits typed.                                                                                                                                                        |
| Speckit workflow                                                                  | specify → plan → tasks → implement; freehand edits only for review fixes.                                                                                                                                                                                 |
| Test code in separate files                                                       | All new Rust tests in `*_tests.rs` with `#[cfg(test)] #[path]`, as the link module does; frontend checks in `scripts/`.                                                                                                                                   |
| 500-line limit                                                                    | `host_task.rs` (498), `join_task.rs` (447), `LinkSheet.vue` (615!) are at or over it: new code goes into new files (`connections.rs`, `resume_host.rs`, `resume_join.rs`, `LinkTransfer.vue`); `LinkSheet.vue` loses lines instead of gaining them (R10). |
| UI feedback rule (toast for errors, no inline success, state is the confirmation) | Errors of resume, cancel and the info are toasts with a fixed id; "paused" is a standing state and stays inline with its two buttons (FR-018).                                                                                                            |
| graphify-first authoring                                                          | Candidates evaluated below; one refactor proposal for the operator (Loader.vue).                                                                                                                                                                          |
| One implementation per rule                                                       | Speed: `transferSpeed.ts`. Page serving: `serve_pull`. Page applying: `Inbox::receive`. Dialing: the node's dial helpers. Rendezvous: untouched. Nothing is duplicated.                                                                                   |
| i18n de + en, "HaexVault", iroh-Relay / Nostr-Relay, no bare "Relay", no "Layout" | Keys under `onboarding.link.*` and `settings.link.*`; the info names "iroh-Relay" and the relay's host.                                                                                                                                                   |
| Every device and OS                                                               | One code path for all; the classification of private addresses is a pure function tested on Linux for all address families (IPv4, IPv6, ULA, link-local).                                                                                                 |
| Agent attribution                                                                 | None in commits, comments or docs.                                                                                                                                                                                                                        |

### graphify-first: candidates evaluated

| Need                                         | Candidate                                                                                                               | Decision                                                                                                                                                                                                       |
| -------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Speed of a transfer                          | `src/lib/transferSpeed.ts`, `src/composables/useTransferSpeed.ts`, `SyncRuleSpeed.vue`                                  | Reused as is: `useTransferSpeed(() => done)`, `formatSpeed`. No new speed code.                                                                                                                                |
| Percent of a link                            | `src/lib/sync/linkProgress.ts` (`linkPercent`)                                                                          | Reused; one sibling function for MB text next to it.                                                                                                                                                           |
| Squirrel                                     | `src/components/files/Loader.vue` (sprite, `gnaw` keyframes, reduced motion)                                            | **Near-identical, needs a change: refactor proposal below.** Awaiting the operator's answer before touching it.                                                                                                |
| Serving the rest of a snapshot               | `serve_pull(&replica, &Vector)` used in `host.rs`                                                                       | Reused: it already takes a vector; the link passes an empty one today.                                                                                                                                         |
| Applying pages                               | `Inbox::receive` in `join.rs`                                                                                           | Reused: pages are applied through the same inbox, so a page received twice is handled where sync handles it (verified in stage D, task for a duplicate-page test).                                             |
| Extra ALPN on the node                       | `sync/endpoint_protocols.rs` (router handlers beside `haex-sync/1`)                                                     | Reused: the resume handler registers there.                                                                                                                                                                    |
| Dialing a peer through the shared relay list | spec 105 list-based dialing in the node (`dial_alpn`)                                                                   | Used by the main device only for ordinary sync; the new device uses its link endpoint with the remembered address and the relay list of its `JoinConfig` (R4).                                                 |
| Path of a connection                         | `path_kinds()` in `sync/endpoint.rs:503` (log string), `PeerClient::route()` in `files/peer/client.rs:57` (`LinkRoute`) | **Two single-purpose copies.** New shared `sync/connections.rs` (registry, hook, classification); both candidates are rewritten to use it; `LinkRoute` stays as the run log's type, derived from the registry. |
| Signing domain for a resume                  | `Domain::LinkResume` in `sync/signing.rs`, `LinkMessage::Resume` in `wire.rs`                                           | Both exist and are unused. The domain is reused for the MAC; the unused variant is left in place (postcard indices) and documented as superseded.                                                              |

**Refactor proposal (graphify-first rule), for the operator's approval before stage A touches it**

1. Candidate: `src/components/files/Loader.vue:1-86`, the sprite image, the `gnaw` and `breathe` keyframes and the
   reduced-motion rule.
2. Proposed shape: move the sprite markup and its CSS into `SquirrelNut.vue` (props: `class` for the size); `Loader.vue`
   keeps its delay, dimming overlay and text and renders `SquirrelNut`; the link component renders it too.
3. Lines saved against a copy: about 30 (markup 10, CSS 20) and, more importantly, one place to change the
   animation.
4. One call site as proof: `Loader.vue` itself, after the extraction, renders exactly as before (the e2e
   `files-loading` test is unchanged).

## Project Structure

### Documentation (this feature)

```text
specs/106-link-transfer-resilience/
├── spec.md
├── plan.md                  # this file
├── research.md              # decisions R1-R12
├── data-model.md            # stored records, states, derived values
├── quickstart.md            # manual and e2e validation
├── contracts/
│   ├── tauri-commands.md    # new and changed commands and events, bindings
│   ├── wire.md              # haex-link/1 as changed, and haex-link-resume/1
│   └── ui.md                # the shared component, the info, texts, test ids
├── checklists/requirements.md
└── tasks.md                 # by /speckit-tasks
```

### Source Code (repository root)

```text
src-tauri/src/sync/link/
├── status.rs                # + `remoteId` on LinkingStatus / LinkJoinState, Paused states
├── rendezvous.rs            # NEW (PR A2): `Rendezvous` moved out of host_task.rs (it is at 498 lines)
├── applied.rs               # NEW (PR A2): reads `Applied` acknowledgements while pages are written
├── progress_sync_tests.rs   # NEW (PR A2): host and new device show the same progress
├── resume_record.rs         # NEW: the new device's resume record
├── path_log.rs              # NEW: link timings and the relay-path reason for the diagnostic log
├── resume_host.rs           # NEW: the haex-link-resume/1 handler on the main device
├── resume_join.rs           # NEW: the new device's dial, proof and continue loop
├── resume_*_tests.rs        # NEW
├── join.rs                  # + record at Plan, resume entry that skips the proof exchange
├── join_task.rs             # ConnectionLost mid-transfer -> Paused instead of discard; retry loop
├── host.rs / host_task.rs   # peer name in the record; Paused derived from `transferring` records
├── pending.rs               # + peer_name column; list of paused records
└── wire.rs                  # + appended variants (contracts/wire.md)
src-tauri/src/sync/connections.rs            # NEW: ConnectionRegistry, the EndpointHooks, classification (pure, tested)
src-tauri/src/sync/connections_tests.rs      # NEW
src-tauri/src/sync/endpoint.rs               # installs the hook; path_kinds() asks the registry
src-tauri/src/files/peer/client.rs           # route() asks the registry
src-tauri/src/sync/endpoint_protocols.rs     # registers the resume handler
src-tauri/src/sync/wire.rs                   # + LINK_RESUME_ALPN
src-tauri/src/sync/commands.rs               # + link_join_resume_now, link_paused_list, link_paused_cancel
src-tauri/src/instances/link_vault.rs        # keep-on-pause, `.paused` marker, reopen with passphrase
src-tauri/src/identity/migrations.rs         # + link_join_resume_no_sync, pending_links peer_name
src/components/link/LinkTransfer.vue         # NEW: bar, percent, MB, speed, squirrel, info button, paused state
src/components/connection/ConnectionInfo.vue # NEW: info button + popover by remote device; used everywhere
src/components/files/SquirrelNut.vue         # NEW by refactor of Loader.vue (pending approval)
src/lib/sync/linkProgress.ts                 # + sizeText
src/components/onboarding/LinkSheet.vue      # uses LinkTransfer; loses lines
src/components/onboarding/LinkServerSettings.vue # NEW: the server settings block moved out of LinkSheet.vue
src/components/settings/LinkDeviceView.vue   # uses LinkTransfer
src/i18n/locales/{de,en}.json                # texts
scripts/check-link-progress.ts               # NEW: pure checks (sizeText, empty/unknown total)
```

**Structure Decision**: all protocol and state code stays in the existing `sync/link/` module in new files, so the
files at the 500-line boundary do not grow; the shared UI goes into one component both views use, which also
brings `LinkSheet.vue` below the boundary.

## Stages (one PR each)

| Stage | Content                                                                                                                                                        | Needs                            | Spec                     |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- | ------------------------ |
| A     | `LinkTransfer.vue`, size and speed, squirrel (and the `SquirrelNut` refactor if approved)                                                                      | nothing                          | FR-001 to FR-004, US1    |
| A2    | `link/rendezvous.rs` extracted from `host_task.rs`, `Plan` with the link id, `Applied { done }` acknowledgements, host shows the confirmed progress            | nothing                          | FR-019, US1              |
| B1    | `connections.rs` (registry, hook on both endpoints, classification), command + event, replace `path_kinds` and `PeerClient::route`, diagnostic timings         | nothing                          | FR-005 to FR-009, US2    |
| B2    | `ConnectionInfo.vue`, placed in the link views, own-devices list, file manager's remote places, extension peers (the inventory of UI places is the first task) | A, B1                            | FR-005, FR-008, US2      |
| C     | Measurement on two real devices (done 2026-12-15, research R2a): log lines for address classes, path events and NAT counters                                   | B                                | US4, FR-009              |
| C2    | Android local network permission: manifest, plugin permission, ask before first use, blocked state in the info, state in the log                               | C                                | FR-020 to FR-024, SC-008 |
| D     | Pause and continue in the running app: wire, resume handler, resume dial, `Paused` UI                                                                          | A (state shown in the component) | FR-010 to FR-014, US3    |
| E     | Survive an app restart: marker, start-page entry, passphrase, cleanup rule                                                                                     | D                                | FR-015                   |
| F     | Optional: Android foreground service                                                                                                                           | D measured on a phone (SC-005)   | FR-016                   |
| G     | Closing: spec 024 pointer, real-device runs, main CI check                                                                                                     | all                              | all                      |

A and B are P1 and small; D is the large one and is split in two commits groups (wire + host, then join + UI) if it
approaches 1000 lines.

## Re-check after design

The design adds one inbound handler (`haex-link-resume/1`) to the node. It answers only a message whose MAC checks
under a stored session secret and closes the connection otherwise, without distinguishing "unknown link" from "wrong
MAC" (contracts/wire.md), so it adds no oracle. Everything else is within the table above; no violation to justify.

## Complexity Tracking

None.
