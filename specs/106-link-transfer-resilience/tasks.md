# Tasks: Linking shows what it does, and survives a standby

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: required. The constitution asks for tests with every behavior change, in files separate from production code
(Rust: `*_tests.rs` declared with `#[cfg(test)] #[path = "…"] mod tests;`; frontend logic: `scripts/check-*.ts` run with
`node --test`). Each phase lists its tests first; write them, see them fail, then implement.

**Commands**: always through the devShell, from the worktree you work in:
`nix develop --command scripts/with-nix-host-bridge.sh cargo test -j 4 --manifest-path src-tauri/Cargo.toml <filter>`
and `nix develop --command pnpm <script>`. Run only targeted Rust tests. Format every touched Markdown or JSON file with
`pnpm exec prettier --write` before committing.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Paths are relative to the repository root; `sync/` means `src-tauri/src/sync/`, `link/` means
`src-tauri/src/sync/link/`.

**Stories** (spec.md): US1 size, speed and squirrel · US2 connection info everywhere · US3 pause and continue · US4
same-network speed.

## Pull requests

One PR per slice, each mergeable and green alone (plan.md, "Stages"). Conventional Commits, no squash.

| PR  | Tasks           | Delivers                                                                                                    |
| --- | --------------- | ----------------------------------------------------------------------------------------------------------- |
| A   | T001, T002–T013 | US1: size, speed, squirrel on both devices                                                                  |
| A2  | T014–T024       | US1: both devices show the same progress (`Applied`)                                                        |
| B1  | T025–T034       | Foundational: one registry of every iroh connection's path, replacing the two single readings               |
| B2  | T035–T043       | US2: `ConnectionInfo` in the link views, own devices, file places, extension peers                          |
| C   | T044–T047       | US4: measurement in the log (address classes, path events, NAT counters), run on a real phone; cause in R2a |
| C2  | T048, T089–T100 | US4: Android local network permission, the fix R2a names; T099 measures the speed afterwards                |
| D   | T049–T072       | US3: pause and continue in the running app (wire, host, join, UI)                                           |
| E   | T073–T080       | US3: survive an app restart                                                                                 |
| F   | T081–T082       | optional: Android foreground service, only if SC-005 on a phone asks for it                                 |
| G   | T083–T088       | spec 024 note, real-device runs, main CI check                                                              |

A, A2 and B1 do not depend on each other and can run in parallel. B2 needs A and B1. C needs B1. D needs A (the paused
state is shown in `LinkTransfer`) and A2 (`Plan` with the link id and `Applied`, which a continue builds on). E needs D. D is large: if it nears 1000 lines, split after T061 (wire and host first, join
and UI second).

## Phase 1: Setup

- [x] T001 [P] Add `"check:link": "node --test scripts/check-link-progress.ts scripts/check-connection-info.ts"` to `package.json` and a `corepack pnpm check:link` step next to `check:onboarding` in `.github/workflows/ci.yml`.

---

## Phase 2: User Story 1 - See how far the transfer is, in size and speed (P1) — PR A

**Goal**: both devices show percent, "x of y MB", the speed and the gnawing squirrel while the transfer runs.

**Independent test**: link a device with a vault of known size; read size, total and speed on both devices; the squirrel is
visible until the end and gone after.

- [x] T002 [P] [US1] Tests in `scripts/check-link-progress.ts` for the new `sizeText(progress)` (contracts/ui.md): `{done: 212e6, total: 480e6}` gives the `done`/`total` pair in decimal MB; below 1 MB it gives kB; `null`, `undefined` and `total <= 0` give `null` (never `0 of 0 MB`, `NaN`, `Infinity`); `done > total` is clamped to `total`. Also SC-001: fed a steady 8 MB/s series of samples, `downloadSpeed` is within 20 % of 8 MB/s once 10 s have passed, and `null` once 5 s have passed with no new sample. Also the existing `linkPercent` cases (`null` → `null`, `total <= 0` → `100`, capped at `100`).
- [x] T003 [US1] Add `sizeText` to `src/lib/sync/linkProgress.ts` next to `linkPercent`, using `formatSpeed`'s decimal units from `src/lib/transferSpeed.ts` (extract a shared `formatBytes` there only if `formatSpeed` already has the same unit logic; do not write a second copy). Make T002 pass.
- [x] T004 [P] [US1] Update `link/host_task_tests.rs`: the test `progress_within_the_same_percent_is_not_announced_again` now also expects an announcement when `done` moved by at least 1 MB inside one percent, and still none when it moved less (research R3); add a case for a small vault (total below 1 MB: announced per percent only).
- [x] T005 [US1] In `link/host_task.rs`, `Shared::transferred`: announce when the whole percent changed **or** `done` moved by at least 1 MB since the last announcement (a `const ANNOUNCE_BYTES: u64 = 1_000_000`). Make T004 pass. Add nothing else to the file (498 lines).
- [x] T006 [US1] Refactor, approved by the operator on 2026-12-02: create `src/components/files/SquirrelNut.vue` holding the sprite markup, the `gnaw` and `breathe` keyframes and the reduced-motion rule moved out of `src/components/files/Loader.vue` (prop: a `class` for the size). `Loader.vue` keeps its delay, dimming overlay and text and renders `SquirrelNut`. No visible change: the existing e2e step that reads `files-loading` stays unchanged and green.
- [x] T007 [P] [US1] Add the texts for `link.size` (`{done} of {total} MB` / `{done} von {total} MB`) and the `link.transfer.*` keys the component needs to `src/i18n/locales/de.json` and `en.json` (contracts/ui.md, "Texts"). The user-facing name is HaexVault; no bare "Relay".
- [x] T008 [US1] Create `src/components/link/LinkTransfer.vue` (contracts/ui.md): props `progress`, `remoteId`, `paused`, `reconnecting`, `label`; `SquirrelNut` (80 px, `data-testid="link-transfer-squirrel"`) while `progress` moves and not paused; `UiProgress` (indeterminate while `progress` is `null`); one line `percent · size · speed` with each part absent while unknown (`link-transfer-size`, `link-transfer-speed`), speed from `useTransferSpeed(() => progress.done)` and `formatSpeed`, no new speed code. Keep the test ids `link-transfer-bar`, `link-progress-bar`, `link-progress-percent`. Leave out the info button and the paused part; they arrive in T037 and T070.
- [x] T009 [US1] Use `LinkTransfer` in `src/components/onboarding/LinkSheet.vue` (replaces the progress block around `link-progress`, lines 540–570 today) and in `src/components/settings/LinkDeviceView.vue` (the `sending` phase). Keep `data-testid="link-progress"` and `data-state` on the sheet's wrapper. The sheet loses lines; do not add any to it.
- [x] T010 [US1] Move the server-settings `<details>` block of `src/components/onboarding/LinkSheet.vue` (about lines 480–537, the `link-servers-*` test ids) into `src/components/onboarding/LinkServerSettings.vue`, unchanged in behavior and ids. This is the concrete step that brings the sheet toward the 500-line limit; whatever is still over it after T009 and this task is recorded in the PR description with the next split named.
- [x] T011 [P] [US1] Extend the link scenario in `scripts/e2e/lib/sync-ui.ts` (and the scenario that calls it) to read `link-transfer-size` and `link-transfer-squirrel` on both devices during the transfer and to assert the squirrel is gone after `done`. The e2e runs only on main: put the observed values into the assertion messages so a failure names what it saw.
- [x] T012 [US1] Run `pnpm lint`, `pnpm typecheck`, `pnpm format:check`, `pnpm check:link`, and the targeted `cargo test -j 4 … host_task`; fix what they show.
- [ ] T013 [US1] Manual M1 of quickstart.md on a phone and a desktop (size, speed, squirrel); note the result in the PR description.

**Checkpoint**: PR A.

---

## Phase 2b: User Story 1, continued - both devices show the same progress (P1) — PR A2

**Goal**: the main device shows what the new device has stored, so the two percentages agree (FR-019, SC-007).

**Independent test**: run a transfer in the two-device harness and sample both sides' progress; the main device's value is never above the new device's and they differ by at most one percent or one page.

- [x] T014 [US1] Extract `Rendezvous` (the struct and its `impl`, about lines 405–480) from `link/host_task.rs` into `link/rendezvous.rs` with no change in behavior, so that the later tasks that touch `host_task.rs` do not take it over 500 lines (it has 498). `link/host_task_tests.rs` passes unchanged; `host_task.rs` ends below 450 lines.
- [x] T015 [P] [US1] Tests in `link/wire_tests.rs`: `Plan { total, link_id }` and `Applied { done }` round-trip through postcard, and a frame of one does not read as the other.
- [x] T016 [US1] In `link/wire.rs` change `Plan` to `Plan { total: u64, link_id: [u8; 32] }` and append `Applied { done: u64 }` (new device to main device) to `LinkMessage` (contracts/wire.md). There is no new ALPN and no version: the protocol changes in place (research R5). Make T015 pass.
- [x] T017 [US1] (dropped, research R5) The spike for a second ALPN is not needed: there is no installed version to stay compatible with (operator, 2026-12-02). What iroh 1.3 offers for later (several ALPNs in one handshake) is recorded in `research.md` R5.
- [x] T018 [US1] (dropped, research R5) No negotiation to test.
- [x] T019 [US1] (dropped, research R5) No negotiation to implement; `Plan` carrying the link id and the join side reading it are part of T016 and T021.
- [x] T020 [P] [US1] Tests of the confirmed progress in `link/progress_sync_tests.rs` on the two-device harness (`sync/test_support.rs`): the values the main device reports are monotone, equal to what the new device stored (the same sequence, so one report per stored page) and end at the total; an `Applied` above the announced total or below an earlier one ends the link as a protocol error (and is not shown); the `Done` after `Transfer` is still handled when `Applied` frames came before it, and so is an `Abort`.
- [x] T021 [US1] In `link/join.rs` read the link id from `Plan` (kept for PR D, unused until then) and send `Applied { done }` after each page was stored (after every page, no throttle; `done` counts from the start of this connection's plan); the new device's own progress is unchanged. Make the join side of T020 pass.
- [x] T022 [US1] In `link/host.rs` send `Plan` with the link id and read `Applied` frames while pages are written (one reader that returns the first message that is not `Applied`, which `host::run` then treats as the `Done` it waits for) and call `on_progress` from them. Put the reader in a new `link/applied.rs`, not into `host.rs` (415 lines). Make T020 pass.
- [x] T023 [P] [US1] SC-007 test in `link/progress_sync_tests.rs`: sample the main device's and the new device's progress at many moments of one transfer of several pages; the difference is at most one percent or one page and the main device's is never the larger. Failure messages name both values and the moment. Extend the link scenario in `scripts/e2e/lib/sync-ui.ts` to read both devices' `link-progress-percent` at the same time and assert the same.
- [ ] T024 [US1] Run `cargo fmt --check`, `cargo clippy`, the targeted `link` and `sync::wire` tests and `pnpm check:link`; manual M1 again on a phone: the two percentages move together (note it in the PR description).

**Checkpoint**: PR A2.

---

## Phase 3: Foundational — one registry of every iroh connection (blocks US2 and US4) — PR B1

**Purpose**: today there are two single-purpose path readings (`path_kinds` in `sync/endpoint.rs:503`, `PeerClient::route`
in `files/peer/client.rs:57`). Replace them with one registry fed by one iroh hook (research R1).

- [x] T025 [P] Tests for the classification in `sync/connections_tests.rs`: IPv4 `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `127.0.0.0/8` → `local`; IPv6 `fc00::/7`, `fe80::/10`, `::1` → `local`; a public IPv4 and a public IPv6 → `internet`; shared address space `100.64.0.0/10` → `internet` (documented: an overlay network is not shown as the local network); a relay URL with a port and a path → `relay` with the host name only; no selected path → `none`. Declare the module in `sync/mod.rs`.
- [x] T026 Create `sync/connections.rs` with the pure `classify(selected: Option<&TransportAddr>) -> ConnectionPath` and `purpose_of(alpn: &[u8]) -> Option<Purpose>` (`SYNC_ALPN` → `sync`, `FILES_ALPN` → `files`, `EXT_PEER_ALPN` → `extensions`, `LINK_ALPN` (and `LINK_RESUME_ALPN`, once it exists) → `link`; an unknown ALPN → `sync` is **not** allowed: it returns `None` and the connection is not listed, with a log line). `ConnectionPath` and `Purpose` export to `src/types/bindings/` with `ts-rs` as in contracts/tauri-commands.md. Make T025 pass.
- [x] T027 [P] Tests for the registry in `sync/connections_tests.rs` with a fake event feed (an internal enum of "snapshot", "selected changed", "closed", so no iroh connection is needed): an entry appears with the snapshot; it changes when the selected path changes and the change notification names the remote id; it is removed when the feed ends; two connections to one remote with different purposes are two entries; `entries_of(remote)` returns only that remote's.
- [x] T028 Add the `ConnectionRegistry` to `sync/connections.rs`: a map from a connection key (`Connection::stable_id()`, so two connections to one remote are never mixed up) to `(remote id, purpose, path)`, a change sink (`on_change`, called with the hex id of the remote whose entries changed; the interface event is its one consumer, so no broadcast channel), and `entries_of(Option<remote>)`. Make T027 pass. Keep the file under 500 lines; the hook goes in T030.
- [x] T029 [P] Test with two real loopback endpoints (as the existing endpoint tests do, no relay, `sync/endpoint_tests.rs` style) in `sync/connections_tests.rs`: after a connection between them, both registries list one entry with the right purpose and the class `local`; after the connection closes, no entry is left.
- [x] T030 Implement `EndpointHooks::after_handshake` for the registry in `sync/connections.rs`: read `conn.remote_id()`, the ALPN and `conn.paths()` for the snapshot, take `conn.path_events()` (it does not borrow the connection) and spawn the task that applies the events; **never keep a strong `Connection`** (iroh's hook documentation). The hook always returns `Accept`. Make T029 pass.
- [x] T031 Install the hook on both endpoint builders: `sync/endpoint.rs:200` (the node; the registry lives in `Inner`, reachable through `SyncNode`) and `link/join_task.rs:426` (`bind`; the new device's registry lives next to `LinkJoin`). Nothing else may read a path.
- [x] T032 [P] Tests in `sync/connection_commands_tests.rs` for `connection_paths(remoteId)` (contracts/tauri-commands.md): `null` returns all entries, an id returns only its entries, an unknown id returns an empty list.
- [x] T033 Add the command `connection_paths` and the event `connections-changed` (payload: the changed remote ids) in a new `sync/connection_commands.rs` (`sync/commands.rs` is over its limit), register them in `src-tauri/src/lib.rs`, export the bindings. The command answers from the node's registry, or from the join's registry while a join runs and no vault session exists. Make T032 pass.
- [x] T034 Replace the two single readings by the registry: `path_kinds()` in `sync/endpoint.rs` asks the registry and logs the same string as before (an existing or new test pins the format); `PeerClient::route()` in `files/peer/client.rs` returns `LinkRoute` from `connections::selected_route(&Connection)`, which classifies the selected path with the same `classify` as the registry and adds the rtt from the path's stats (the rtt moves all the time, so it is read, not stored). Check with `graphify query "who reads connection paths"` and `grep -rn "\.paths()" src-tauri/src` that no other reading remains; keep `LinkRoute` as the run log's type. Run the `files::peer` and `file_sync` targeted tests.

**Checkpoint**: PR B1. Every iroh connection of the app is listed once, with its path.

---

## Phase 4: User Story 2 - See how two devices are connected, wherever they are (P1) — PR B2

**Goal**: one info button with a popover, the same everywhere: the link views, own devices, file places that are a device or
a contact, extension peers.

**Independent test**: link two devices on one network and read the info; block the direct path in the e2e rig and read it
again; open the info of the same device in the devices list and the file manager.

- [x] T035 [P] [US2] Tests in `scripts/check-connection-info.ts` for the pure choice of what the popover shows (a function `connectionBlocks(entries)` in `src/lib/connectionInfo.ts`): no entries → one `none` block; one entry per purpose → one block each, ordered link, sync, files, extensions; a `relay` entry keeps its host; an entry with an unknown `kind` is shown as `none`, never hidden.
- [x] T036 [US2] Create `src/lib/connectionInfo.ts` with `connectionBlocks`. Make T035 pass.
- [x] T037 [US2] Create `src/components/connection/ConnectionInfo.vue` (contracts/ui.md): prop `remoteId: string | null`; the info button (`lucide:info`, `data-testid="connection-info-button"`) and a popover (`connection-info`, one `connection-info-kind` per entry); reads `connection_paths(remoteId)` and re-reads on `connections-changed` for that id; no address, no key, no link. Texts under `connection.info.*` in `src/i18n/locales/de.json` and `en.json`, "iroh-Relay" never a bare "Relay", user-facing name HaexVault. Errors of the read are a toast (`toast.error`, fixed id `connection-info-read`).
- [x] T038 [US2] **Inventory first**: list every place in the UI that shows another device or contact reachable over iroh (start from `src/components/settings/DeviceRow.vue` and `FederationView.vue`, `src/components/files/Places.vue` and the sources of `useFiles.ts` (`sources.devices`, contact shares), `src/components/contacts/FileSharesSection.vue`, `src/components/extensions/PeerInvitationDialog.vue` and the extension peer lists, `src/components/chat/PeerConversation.vue` only to confirm it has no iroh connection) and write the list, with the field that gives each device's endpoint id, into the PR description and into a short "Places" table at the end of `contracts/ui.md`. A place missing from the table is a bug (FR-005).
- [x] T039 [US2] Where a place has no endpoint id in its data yet, add it to the Rust view the place reads (for own devices `sync/device_view.rs`, for file sources and contact shares the view they come from), with its test, and to the generated binding.
- [x] T040 [US2] Place `ConnectionInfo` in the link views through `LinkTransfer` (`remoteId` from `LinkingStatus.remoteId` and `LinkJoinState.remoteId`, contracts/tauri-commands.md): add `remoteId` to `LinkingStatus`, `LinkJoinState::WaitingForConfirmation` (now a struct variant) and `Transferring` in `link/status.rs`, fill it in `link/host_task.rs` and `link/join_task.rs` from the connection's remote id, update `link/status_tests.rs` and the bindings.
- [x] T041 [US2] Place `ConnectionInfo` in every other place of the T038 table (own devices row, the file sidebar's devices and contact shares; extension peers have no host interface, see the Places table), one line of markup each, no logic in the places.
- [x] T042 [P] [US2] e2e in the existing rig (`scripts/e2e/`): read `connection-info-kind` in the link sheet of two devices of the rig (`local`), and with the direct path blocked (`relay`); open the info in the devices list and in the file manager for the same pair. Failure messages name what was seen. **Done in B2 for the devices list** (the info of the other device reads `local` in the rig, `scenarios/sync-link.test.ts`); the blocked-direct-path (`relay`) case and the file manager are left to a follow-up, since the rig has no switch for a blocked path yet.
- [ ] T043 [US2] Run `pnpm lint`, `pnpm typecheck`, `pnpm format:check`, `pnpm check:link`; manual M2 of quickstart.md on a phone.

**Checkpoint**: PR B2.

---

## Phase 5: User Story 4 - Linking on the same network is as quick as the network allows (P2) — PR C

**Goal**: find why the transfer is slow on one network, then fix that cause. The measurement comes first (research R2).

**Independent test**: link two devices on one network with a vault of known size; read time, speed and path against SC-004.

- [x] T044 [P] [US4] Tests in `link/path_log_tests.rs` for the summary of one link side (a pure `LinkTimings` value): time to first page, time until the path first became `local` or `internet` (or "never"), bytes, pages, wait time and apply time summed; the line it renders carries no key and no address, and says "relay after 5 s" with the counts of direct addresses offered when the path stayed a relay (FR-009).
- [x] T045 [US4] Create `link/path_log.rs` (`LinkTimings`, its renderer) and use it in `link/join.rs` (time around `Inbox::receive` and around the wait for the next frame) and `link/host.rs` (page write time); write the line to the diagnostic log (spec 098, `diagnostic_log`) when a link ends, either way. Make T044 pass. Also log, 5 s after connect, the reason a relay path persists: direct addresses offered by the meeting (`link/host_task.rs` already logs the count), whether the endpoint was bound to one address (`app_bind_addr`), the relay mode.
- [x] T046 [US4] Manual M6 of quickstart.md: two real devices on one Wi-Fi, a vault of known size; collect both devices' log lines and the speed shown. Done 2026-12-15 on a desktop and an Android 17 phone; the log also gained the address classes of the meeting and of the relay line, the path events of a link connection and its NAT-traversal counters (5, 15, 40, 90 s), because the planned lines alone could not tell a missing address from an unreachable one.
- [x] T047 [US4] Write the figures and the cause into `research.md` as R2a. Done 2026-12-15. SC-004's MB/s is not set yet: no direct path existed to measure it on; T099 sets it.
- [x] T048 [US4] Fix the cause R2a names. It is none of research R2's three hypotheses (the app was not allowed to use the local network), so the fix is the stage C2 tasks below; this task is done when T098 is.

**Checkpoint**: PR C.

---

## Phase 5b: User Story 4, continued - the app may use the local network (P2) — PR C2

**Goal**: on Android 17 the app declares and asks for the local network permission (FR-020 to FR-024), so a link and a
sync with a device on the same Wi-Fi run on a direct path (research R2a, R13).

**Independent test**: on an Android 17 phone, a fresh install of the release-signed build: start a link to a desktop on
the same Wi-Fi; the app explains and asks; after "allow" the info says `local` within 5 seconds (SC-008).

- [x] T089 [US4] **First, on the phone** (research R13, "to verify"): with a debug build that declares the permission, write down the system dialog of Android 17 for it, whether it shares a group with a permission the app already uses, what the plugin reports after "don't allow" and after "don't ask again", and whether a path moves to direct by itself after a grant in the settings. Put the findings into `research.md` R13 and adjust T091 to T097 if they differ.
- [x] T090 [P] [US4] Tests for the decision in a new `local_network_tests.rs`: `ensure` returns `granted`, `denied` or `not_required` from the three answers the plugin can give (granted, denied, "the system knows no such permission"); a refused-for-good answer is `denied` and asks no second time within the same start of a link (FR-021); the result is never read from a stored flag.
- [x] T091 [P] [US4] A check next to `scripts/check-android-versions.ts` (Node, wired into the same `pnpm` script): the manifest of `src-tauri/gen/android` declares `android.permission.ACCESS_LOCAL_NETWORK` whenever `targetSdk` is 37 or higher, so the permission cannot be lost in a manifest regeneration (FR-020).
- [x] T092 [US4] Declare `<uses-permission android:name="android.permission.ACCESS_LOCAL_NETWORK" />` in `src-tauri/gen/android/app/src/main/AndroidManifest.xml`. Make T091 pass. Check with `aapt2 dump permissions` on a debug APK that the merged manifest has it.
- [x] T093 [US4] Add `Permission::LocalNetwork` (alias `local_network`) in `src-tauri/plugins/haex-android/src/lib.rs` and its Kotlin side in `HaexAndroidPlugin.kt`, next to `Contacts`; on a system that knows no such permission the check answers "not required", from the system, not from a version number (FR-024).
- [x] T094 [US4] Create `src-tauri/src/local_network.rs` with `ensure(app) -> LocalNetwork` (`granted`, `denied`, `not_required`) and the two commands `local_network_permission` and `local_network_request` (contracts/tauri-commands.md), registered in `lib.rs`, bindings exported. Make T090 pass.
- [x] T095 [US4] **Every call site** (grep, write the list into the PR description): the link on the main device (`link/host_task.rs`), the link on the new device (`link/join_task.rs`), the start of the own-device synchronization, and the other users of the node's endpoint (file access `files/peer`, extension channels). Ask at the first three, through T096's sheet; the others get no prompt of their own (FR-021, R13). A caller that dials without asking first is a bug.
- [x] T096 [US4] The sheet before the system dialog (`src/components/permissions/LocalNetworkSheet.vue`, contracts/ui.md) and its texts in German and English; not shown when the permission is granted or not required; "allow" calls `local_network_request`; "not now" continues the link or sync through the relay (FR-022). A failing request is a toast (FR-018).
- [x] T097 [US4] `ConnectionInfo`: for a `relay` block on a phone where `local_network_permission` is `denied`, the standing line and the button "Open settings" (contracts/ui.md); the plugin opens the app's page of the system settings (add the command if the plugin has none). Extend `scripts/check-connection-info.ts` and its function `connectionBlocks` for the new block (T035's pattern).
- [x] T098 [US4] Write the permission state into the relay reason line (`link/path_log.rs` `relay_reason`, `link/path_watch.rs` `DirectContext`): `local network permission: granted|denied|not required` (FR-023), with its test in `link/path_log_tests.rs`. Closes T048 when it passes with the rest of this phase.
- [x] T099 [US4] Manual M7 of quickstart.md on the Pixel (fresh install, release-signed; then deny; then grant in the settings). Then measure a link of known size on the direct path and write the speed into `research.md` R2a as an addendum and into `spec.md` SC-004; if the page apply bounds the speed, add the tasks for it here and name them in `plan.md` (R2's hypotheses 2 to 4). Done 2026-12-25 with a debug build beside the release app, as the quickstart allows; the file sync was not measured for comparison.
- [x] T100 [P] [US4] The Android e2e rig: if its emulator image is API 37, grant the permission in its setup so its local paths are not blocked by it; if not, note in `scripts/e2e` why it needs nothing. (The emulator runs API 35, which has no such permission; noted in `scripts/e2e/PLATFORMS.md`.)

**Checkpoint**: PR C2.

---

## Phase 6: User Story 3 - A standby no longer throws the transfer away (P1) — PR D (E from T073)

**Goal**: a break before the last page keeps the new device's vault and the main device's record; the transfer continues
by itself without a new code.

**Independent test**: start a link of a large vault, cut the connection halfway, check that the new device kept its
progress, restore the connection, check the vault is complete and the total sent is within SC-003.

### Wire and storage

- [x] T049 [P] [US3] Tests in `link/wire_tests.rs` (or `sync/wire_tests.rs`): `ResumeHello` and `ResumeAccept` (contracts/wire.md) round-trip through postcard; the variants after the unused `LinkMessage::Resume` keep their indices (a pinned byte string of `Plan` and `Abort` from before this change still decodes); `ResumeHello` over the handshake limit (64 KiB) is rejected.
- [x] T050 [US3] In `link/wire.rs` append `ResumeHello { link_id, nonce_n, vector, schema, mac_n }` and `ResumeAccept { nonce_h, total_remaining, schema, mac_h }` at the end of `LinkMessage`; document `Resume` as superseded and leave it in place. In `sync/wire.rs` add `LINK_RESUME_ALPN = b"haex-link-resume/2"`. Make T049 pass.
- [x] T051 [P] [US3] Tests for the MACs in `link/code_tests.rs`: `mac_n` and `mac_h` (contracts/wire.md) under `Domain::LinkResume`; swapping the roles fails; a different `nonce_n`, `link_id`, endpoint or vector hash fails; two attempts with fresh nonces give different MACs.
- [x] T052 [US3] Add `resume_mac_new(...)` and `resume_mac_host(...)` (and their verifiers, constant-time) to `link/code.rs` over the session secret. Make T051 pass.
- [x] T053 [P] [US3] Migration tests in `identity/migrations` tests: the new vault gets `link_join_resume_no_sync` with the columns of data-model.md (`link_id BLOB 32`, `host_endpoint BLOB 32`, `host_addr BLOB`, `resume_secret BLOB 32`, `total INTEGER`, `done INTEGER`, `started_at INTEGER`, `refusals INTEGER`), one row at most; `pending_links_no_sync` gets `peer_name TEXT`, `plan_total INTEGER` and `plan_done INTEGER` nullable; an existing database migrates with the added nullable columns `NULL`.
- [x] T054 [US3] Add the migration in `src-tauri/src/identity/migrations.rs` (next to `pending_links_no_sync` at line ~651). `pending_links_no_sync` also gets `plan_total INTEGER` and `plan_done INTEGER` nullable (data-model.md). `link_join_resume_no_sync`, `peer_name`, `plan_total` and `plan_done` are `_no_sync`: nothing synchronizes. Make T053 pass.
- [x] T055 [P] [US3] Tests in `link/pending_tests.rs` (create if absent): `store` keeps `peer_name`; `load_paused(now_ms)` returns `transferring` records younger than `MAX_AGE_MS` (24 h from `created_at`) and none older; a record in `awaiting_publication` is not paused. `set_plan_total` and `set_plan_done` persist cumulative progress and `load_paused` returns both.
- [x] T056 [US3] In `link/pending.rs` add the `peer_name` field to `Pending` (read and write) and `load_paused`. Make T055 pass. Add `plan_total`, `plan_done` and `pending::set_plan_total`/`set_plan_done`.
- [x] T057 [P] [US3] Tests for the resume record on the new device in `link/resume_record_tests.rs` (declared in `link/resume_record.rs`): `store`, `load`, `count_refusal` (increments), `reset_refusals`, `delete`; one row at most.
- [x] T058 [US3] Create `link/resume_record.rs` for the record of data-model.md with the functions T057 uses. The secret is read and written only through it and never logged or put in a status. Make T057 pass.

### Protocol

- [x] T059 [US3] Resume record on top of the `Plan` with the link id of PR A2: tests in `link/host_tests.rs` and the join tests that the new device stores the record from `Plan` and links. Implement: `link/join.rs` stores the record when `Plan` arrives (before the first page) with the host's endpoint id and the address of the selected path (`host_addr`).
- [x] T060 [P] [US3] Tests in `link/resume_host_tests.rs` for the handler: a valid `ResumeHello` for a `transferring` record gets `ResumeAccept` and the pages from `serve_pull(&replica, &vector)` — **verbatim**: no page the vector already covers is sent; unknown link id, record not `transferring`, record older than 24 h, wrong MAC, wrong endpoint and a malformed vector each end with the connection closed **and no message sent** (the same observable outcome for all); a second resume for a link while one runs is refused; a record in a vault of another device is unknown. Persist cumulative `plan_done` as pages are sent. On continue, report `done = plan_done`, `total = max(plan_total, plan_done + total_remaining)`, then advance `done` by each sent page; test that growth while paused rebases total without decreasing progress or exceeding total.
- [x] T061 [US3] (handler, throttle, registration and the shared page loop are done in `link/resume_host.rs` and `link/resume_protocol.rs`; open: the `Slot` shown as `transferring` while it runs, with T066) Create `link/resume_host.rs`: the `ProtocolHandler` for `LINK_RESUME_ALPN` (registered through `sync/endpoint_protocols.rs` `Protocols::with`, in the place the node builds its protocols), the checks of T060, the transfer loop shared with `link/host.rs` (extract the page loop of `host::run` into one function both call: one implementation), `Slot` shown as `transferring` while it runs, `FRAME_TIMEOUT` of 20 s on reads after the proofs, and the same throttle the extension channel's admission uses (`extensions/peers/throttle.rs`, `Throttle`; check with graphify that it is generic and extend it rather than copy it) so a stranger's repeated attempts are refused cheaply, with a test (`resume_host_tests.rs`: many attempts from one endpoint id → the later ones are closed before any MAC work). On `Done` run `publish` exactly as the first exchange does. Make T060 pass. Report that progress through the `on_progress` of the first exchange. (Done: a continuation shows as `Slot::Continuing`, which the status reports as a transfer with the progress of all attempts; `link/host_task_tests.rs`.)
- [x] T062 [P] [US3] (cut before the first page, between pages, after the last page, SC-003, SC-007 and growth while paused are done; open: cancel after a cut, with T065) Tests in `link/resume_join_tests.rs` on the two-device harness (`sync/test_support.rs`): cut the connection before the first page, between pages (several cut points) and after the last page but before `Done`; each time the continue ends with the complete vault, equal to a transfer without a cut, with the total pages sent at most 10 % above the vault's size plus one page (SC-003); a page sent twice (replay the last page before the continue) is stored once (compare the stored rows, not the count); `Done` lost after `Transfer` ends as spec 024 R20 says; cancel after a cut leaves no vault and no marker (SC-006). After a continue the two devices' progress agrees as in SC-007 (sampled as in `link/progress_sync_tests.rs`). (Done: the cancel after a cut is `giving_up_a_paused_link_removes_the_vault_and_its_markers` in `link/join_resume_tests.rs`.)
- [x] T063 [US3] Create `link/resume_join.rs`: dial `host_addr` plus the relays of the `JoinConfig` on `LINK_RESUME_ALPN`, send `ResumeHello` with a fresh `nonce_n` and the vector of the vault (the existing `Vector` the sync pull uses, built from the replica), check `ResumeAccept`, then run the receive loop of `link/join.rs` (extract it from `join::run`: one implementation). Persist cumulative `done` after each successfully applied page. On continue, start with the persisted `done` and `total = max(stored total, done + total_remaining)`, advance `done` by each applied page, then handle the `Transfer`/`Done` as in the first exchange. Make T062 pass, including host-data growth without decreasing progress or exceeding total.
- [x] T064 [P] [US3] Tests in `link/resume_join_tests.rs` for the join state machine with an injected clock and a fake dial: a read that errors or sits idle for 20 s ends `transferring` and enters `paused`; retries after 2 s, 5 s, 15 s, then every 30 s; `resume_now` retries at once and does nothing in any other state; a dial that connects and is closed at once counts as a refusal, a connection that gets as far as the proof resets the count, three refusals in a row end with `LinkFailure::CannotContinue`; the retention end (24 h from `started_at`) ends with `CannotContinue`; storage full ends with a failure that is not a pause; a schema or protocol mismatch on continue ends with `CannotContinue`. (Done: the cases are in `link/resume_loop_tests.rs`, where the loop lives.)
- [x] T065 [US3] In `link/join_task.rs` stop calling `vault.discard()` on a break after the record exists: keep the vault open in the `Running` slot, set `LinkJoinState::Paused { progress, reconnecting }`, run the loop of T064 in a new `link/resume_loop.rs` (keep `join_task.rs` from growing past 500 lines), and add `LinkFailure::CannotContinue` in `link/status.rs` with `LinkJoinState::Paused`; `link_join_cancel` removes the vault from the paused state. Update `link/status_tests.rs` and the bindings. (Done: a break after the record exists pauses and runs `link/resume_loop.rs`; the `discard()` calls left in `join_task.rs` are the cases that are no break. Cancel after a cut is still open with T062.)
- [x] T066 [US3] Main device: add `LinkingStage::Paused` (`link/status.rs`); a break of the live link in `link/host_task.rs` leaves the record and the slot ends; `sync_status` reads the paused ones from `pending::load_paused`; add `link_paused_list` and `link_paused_cancel(linkId)` in `sync/commands.rs` (contracts/tauri-commands.md; `linkId` hex, never the secret) with tests in `sync/commands_tests.rs`: the list has the name and the retention end, cancel deletes the record, a returning new device is then refused. Also: two paused links of two new devices are both listed and each cancels on its own; a new `link_code_create` while one is paused does not drop the paused record; after the node restarts (`SyncRuntime` rebuilt on the same database) the paused list still has the link (FR-015, host side). Store `peer_name` when the record is made (`link/host.rs` `prepare`). Call `pending::set_plan_total` in `link/host.rs` when the plan is known (right after `serve_pull`). (Done in another form: a paused link is not a `LinkingStage`; `sync_status` carries `pausedLinks`, read from `pending::load_paused` in `link/paused.rs`, with the tests in `link/paused_tests.rs`. Contracts and `plan.md` name the stage `paused` of `LinkJoinState` for the new device only.)
- [x] T067 [US3] Add `link_join_resume_now` to `sync/commands.rs` and register all new commands in `src-tauri/src/lib.rs`.

### Interface

- [x] T068 [P] [US3] Tests in `scripts/check-link-progress.ts` for the paused view's pure part (`pausedText(progress, name)`): percent from `progress` (continuous after a continue: the percent does not fall back), "waiting" vs "connecting again" from `reconnecting`.
- [x] T069 [US3] In `src/components/link/LinkTransfer.vue` add the paused part (contracts/ui.md, item 6): no squirrel, the standing state with name and percent, the hint, the button "Cancel" (`link-paused`, `link-paused-cancel`); a refusal ending the pause is `toast.error` with the fixed id `link-cannot-continue` and a way to start again with a new code; no inline error line, no success line after continuing.
- [x] T070 [US3] Wire the paused state in `src/components/onboarding/LinkSheet.vue` (state `paused` of `LinkJoinState`) and show the main device's paused links in `src/components/settings/LinkDeviceView.vue` (from `link_paused_list`, each with name, percent, retention end and Cancel). Add the page's `visibilitychange` (to `visible`) and window focus handler that calls `link_join_resume_now`, in `src/composables/` next to the other lifecycle composables (check `useScreenBright.ts` and `usePeerConversation.ts` first for an existing handler to extend). Texts under `link.paused.*` and `link.cannotContinue` in `de.json` and `en.json`.
- [x] T071 [P] [US3] e2e in the existing rig: cut the connection mid-transfer (kill the connection, not the app), observe `link-paused` on both devices, restore, observe `transferring` and `done`; cancel while paused on each side in two runs and check nothing is left. Failure messages name what was seen; the phone-standby case is manual (T072).
- [ ] T072 [US3] Manual M3 and M4 of quickstart.md on a phone: a standby of 10 minutes mid-transfer, then continue; cancel while paused on both sides. Record bytes sent against the vault's size (SC-003, SC-005).

**Checkpoint**: PR D. A standby no longer loses the transfer while the app process lives.

---

## Phase 7: User Story 3, continued - survive an app restart (P1) — PR E

- [x] T073 [P] [US3] Tests in `instances/link_vault` tests: pausing replaces `<vault>.pending` by `<vault>.paused` (empty, no secret) and sets its modification time to the transfer's `started_at`; the start-up cleanup (age check with an injected clock, marker path built only with `PathBuf::join`, so the same tests hold on Windows and macOS file systems) keeps a `.paused` vault younger than 24 h and removes one whose start time is at least 24 h old with its database. Cover an immediate pause and a pause at hour 23, which expires at hour 24 rather than hour 47. A `.pending` vault is removed as before; `keep` and `discard` remove the `.paused` marker.
- [x] T074 [US3] (done as `LinkVault::mark_paused`, which writes the marker when the link pauses so a kill needs no exit hook, and `instances/paused.rs`; `reopen` as specified) In `src-tauri/src/instances/link_vault.rs` add `pause(self)` (closes the database, writes the `.paused` marker, removes `.pending`) and `reopen(app, name, passphrase)` (opens the encrypted vault, reads the resume record); in the cleanup of `instances/cleanup.rs` keep paused vaults inside the retention time. Make T073 pass.
- [x] T075 [P] [US3] Tests in `sync/commands_tests.rs`: `link_paused_vaults()` lists the vault names with a `.paused` marker; `link_join_resume_after_restart(vaultName, passphrase)` with a wrong passphrase returns the usual wrong-passphrase error and leaves the vault and marker; with the right one it opens the vault and runs the resume of T063.
- [x] T076 [US3] (plus `link_paused_vault_remove` for "Remove"; the vault is marked when the link pauses, not at exit) Add `link_paused_vaults` and `link_join_resume_after_restart` (contracts/tauri-commands.md) and make the app-exit path of a paused join call `pause` instead of discarding. Make T075 pass.
- [x] T077 [US3] Start page: list a paused vault as "Linking paused: <vault name>" with "Continue" (asks for the passphrase under its own field; a wrong one shows under the field, not as a toast) and "Remove", in the component that lists vaults on the start page (find with `grep -rl "link_join_start\|instance" src/pages/index.vue src/components/onboarding`); texts in `de.json` and `en.json`.
- [x] T078 [P] [US3] (written as `scripts/e2e/scenarios/sync-link-restart.test.ts`, with the hold of T071 and the new device's application killed; tick after the first green run on `main`) e2e: pause, restart the app of the new device, continue with the passphrase, check the vault is complete.
- [ ] T079 [US3] Manual M5 of quickstart.md on a phone: close the app from the task list while paused, open it, continue.
- [ ] T080 [US3] Run `pnpm lint`, `pnpm typecheck`, `pnpm format:check`, `pnpm check:link`, `cargo fmt --check`, `cargo clippy` and the targeted tests of `link`, `instances` and `sync::commands`.

**Checkpoint**: PR E.

---

## Phase 8: Android foreground service (optional) — PR F

Only after T072 shows that pause and continue is not enough on a phone (research R9). The operator decides.

- [ ] T081 [US3] Decision gate: with the T072 figures, ask the operator whether a foreground service (type `dataSync`, visible notification) is built. If not, close this phase with a note in `research.md` R9.
- [ ] T082 [US3] If yes: a Tauri Android plugin that starts the service while a link transfer runs and stops it at `done`, `failed`, `paused` or cancel; the transfer never depends on it (FR-016). Own tasks and tests are written into this file at that point.

---

## Phase 9: Closing — PR G

- [x] T083 [P] Amend spec 024's link section with a short pointer to this spec (`Plan` with the link id, `Applied`, `haex-link-resume/2`, retention from the start of the transfer) in `specs/024-own-device-sync/`; format with prettier.
- [x] T084 Remove the superseded `LinkMessage::Resume` from the documentation of `specs/024-own-device-sync/contracts/sync-protocol.md` if it is described there as a plan, not as built; leave the enum variant (indices).
- [ ] T085 Run the quickstart's automated table end to end and the manual M1–M6 on a phone and two desktops; note any gap as a bug, never as "intended" (every device and OS).
- [ ] T086 Check the CI of `main` after the merges (e2e runs only there); fix or name any flake before a release tag.
- [ ] T087 `/speckit-analyze` after this file and again before the last PR; resolve what it finds.
- [x] T088 [US3] An app that is ended during the transfer (system kill, swipe-away) keeps the new device's vault: `join::run` reports `Stage::Planned` once the resume record is stored, `join_task::exchange` marks the vault paused then, `link_paused_vaults` lists nothing while a join runs (FR-015). Test: `host_cut_tests.rs` (plan reported after the record, before the first page). Manual check stays T079.

---

## Dependencies

- T001 first (the check script exists before tests use it); T002–T013 (PR A), T014–T024 (PR A2) and T025–T034 (PR B1) are independent; inside A2, T014 (the `Rendezvous` extraction) comes first.
- US2 (T035–T043) needs A (T008) and B1 (T033). US4 (T044–T047) needs B1; T048 waits for T098. Stage C2: T089 first (it can change T091 to T097); T094 needs T090 and T093; T095 and T096 need T094; T097 needs T094; T099 needs T092 to T098 on a phone.
- US3 needs A for the paused part of `LinkTransfer` (T069 after T008); the wire and host work (T049–T061) needs nothing else; T063 needs T058 and T061; T065 needs T063 and T064; T074 needs T065.
- Inside a phase: tests first, then the task that makes them pass; `[P]` tasks touch different files.

## Parallel examples

- A2: T015, T020 (tests) in parallel after T014; T016 → T021/T022.
- A: T002, T004, T007, T011 in parallel; T003 after T002; T005 after T004; T008 after T003, T006, T007; T009 after T008.
- B1: T025, T027, T029, T032 in parallel (all test files); T026 → T028 → T030 → T031/T033 → T034.
- D: T049, T051, T053, T055, T057 in parallel; the implementations T050, T052, T054, T056, T058 follow each its test.

## Traceability

| Requirement                                                                                   | Tasks                                      |
| --------------------------------------------------------------------------------------------- | ------------------------------------------ |
| FR-001 size in MB                                                                             | T002, T003, T007, T008, T009               |
| FR-002 speed from the file sync's measure                                                     | T002, T004, T005, T008                     |
| FR-003 indeterminate until the total is known                                                 | T002, T008                                 |
| FR-004 squirrel while transferring, still with reduced motion                                 | T006, T008, T011, T013                     |
| FR-005 info button everywhere iroh is used, per-connection lines                              | T025–T043                                  |
| FR-006 info follows the path while open                                                       | T027, T030, T037, T042                     |
| FR-007 no key, no numeric address                                                             | T025, T026, T037                           |
| FR-008 same wording and states in every place, de and en                                      | T037, T038, T041                           |
| FR-009 relay-path reason in the diagnostic log                                                | T044, T045                                 |
| FR-010 keep the vault and show paused                                                         | T062, T065, T066, T069, T070               |
| FR-011 continue by itself, only what is missing                                               | T061, T063, T064, T067, T070               |
| FR-012 same end state as a transfer without a break, no page twice                            | T062, T063                                 |
| FR-013 cannot continue: toast and start over                                                  | T060, T064, T065, T069                     |
| FR-014 main device keeps the link (24 h from the start of the transfer), shows paused, cancel | T055, T056, T066, T070                     |
| FR-015 survive an app restart, both devices                                                   | T066 (main device), T073–T080 (new device) |
| FR-016 optional Android service                                                               | T081, T082                                 |
| FR-017 every platform                                                                         | T073, T085                                 |
| FR-018 errors as toasts, paused as standing state                                             | T037, T069, T077                           |
| FR-019 same progress on both devices                                                          | T014–T024, T062, T060                      |
| SC-001 speed accuracy                                                                         | T002, T013                                 |
| SC-002 info right in every two-device case                                                    | T042                                       |
| SC-003 break at any point, at most 10 % extra data                                            | T062, T072                                 |
| SC-004 same-network speed                                                                     | T044–T048, T099                            |
| FR-020 declare the permission                                                                 | T091, T092                                 |
| FR-021 ask before first use, in the app's own words                                           | T090, T093–T096                            |
| FR-022 nothing stops without it; the info says why                                            | T096, T097                                 |
| FR-023 permission state in the relay reason line                                              | T098                                       |
| FR-024 no prompt where the platform has none                                                  | T090, T093, T100                           |
| SC-008 direct within 5 s on Android 17 with the permission                                    | T099                                       |
| SC-005 10-minute standby on a phone                                                           | T072                                       |
| SC-006 nothing left behind                                                                    | T062, T071                                 |
| SC-007 progress agrees within one page                                                        | T023, T020                                 |

## Implementation strategy

1. **MVP**: PR A (US1) — the part the operator sees first, with no protocol change.
2. PR B1 and B2 (US2) — the info, everywhere, from one registry; it is also the measurement base for US4.
3. PR C — measure, then fix the real cause of the slow transfer.
4. PR D, then E (US3) — the largest change; D first for the standby case, E for the restart.
5. F only on evidence; G closes.
