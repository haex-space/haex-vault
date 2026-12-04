# Tasks: Own devices keep finding each other when a relay list changes

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: required. The constitution asks for tests with every behavior change, in files separate from production code
(Rust: `*_tests.rs` declared with `#[cfg(test)] #[path = "…"] mod tests;`; frontend logic: `scripts/check-*.ts` run with
`node --test`). Each user story phase lists its tests first; write them, see them fail, then implement.

**Commands**: always through the devShell, from the worktree you work in:
`nix develop --command scripts/with-nix-host-bridge.sh cargo test -j 4 --manifest-path src-tauri/Cargo.toml <filter>`
and `nix develop --command pnpm <script>`. Run only targeted Rust tests.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Paths are relative to the repository root; `sync/` means `src-tauri/src/sync/`.

## Pull requests

One PR per slice, each mergeable and green alone (plan.md, "Delivery stages"). Conventional Commits, no squash.

| PR  | Tasks                             | Delivers                                                                  |
| --- | --------------------------------- | ------------------------------------------------------------------------- |
| B   | T001–T011                         | Foundational: lists apply to the running node on arrival                  |
| A   | T012, T013, T017, T021, T028–T032 | the second route (US1 for a single changed list, US2 proof), no grace yet |
| C   | T014–T016, T018–T020              | US1 grace record, marker, early end, home-relay guard                     |
| C2  | T022–T027                         | standing hint, the rig run (T022) once the main CI shows the scenarios    |
| D   | T033–T041                         | US3 settings rows, end now                                                |
| F   | T042–T046                         | spec 024 amendment, real-device run, main CI check                        |

T016 is written in two steps: the dial cases ship with A, the grace cases with C.

The hint (T023–T027) can land with C or on its own.

## Phase 1: Setup

- [x] T001 Check whether `iroh`'s `test-utils` feature can be a dev dependency of `src-tauri/Cargo.toml`. Result: it adds about 430 lines and dozens of crates to `Cargo.lock` (`axum`, `clap`, `x509-parser`, …). Rejected; research.md R9 and plan.md say so. The cases that need a relay run on the e2e rig (T016, T029); the Rust tests stay relay-free.
- [x] T002 [P] Add `"check:peers-lost": "node --test scripts/check-peers-lost.ts"` to `package.json` and a `corepack pnpm check:peers-lost` step next to `check:onboarding` in `.github/workflows/ci.yml`.

---

## Phase 2: Foundational (blocks every story)

**Purpose**: today a list that arrives by sync is never applied to the running node, and the Nostr relays apply only at
the next vault open (research, "What the code does today"). Every story needs this closed. No grace logic yet.

- [x] T003 [P] Tests for the relay plan with no grace record in `sync/servers_grace_tests.rs`: `nostr` and `iroh_dial` equal the effective sets; `iroh_map` equals the effective iroh set; an empty effective iroh set gives an empty map (`RelayMode::Disabled`, as today); an invalid URL is dropped. Declare the module in `sync/mod.rs`.
- [x] T004 Create `sync/servers_grace.rs` with the pure `relay_plan(config: &ServerConfig, grace: Option<&Grace>, all_applied: bool, home_missing: bool, now_ms: u64) -> RelayPlan { nostr, iroh_map, iroh_dial }` (data-model.md, "Relay plan"). As built in PR B (#1217) the function takes only `config`; the grace, `all_applied`, `home_missing` and `now_ms` parameters arrive with T018 instead of unused placeholders; the grace branches arrive in T018. Make T003 pass.
- [x] T005 [P] Tests for the Nostr relay diff in `sync/presence_relays_tests.rs`: relays to add and to remove from `have` to `want`; no change gives no calls; an invalid URL is logged and skipped; against the in-process relay (`nostr-sdk` `local-relay`, already a dev dependency) a removed relay is no longer connected and an added one connects.
- [x] T006 Create `sync/presence_relays.rs`: `apply(client, have, want)` calling `Client::add_relay`, `remove_relay` and `connect().and_wait(..)` (confirm the 0.45 method names when writing). Make T005 pass.
- [x] T007 In `sync/presence_loop.rs` replace the `relay_urls: Vec<String>` parameter of `run` with a `tokio::sync::watch::Receiver<Vec<String>>`: connect to the initial value as today, and add a `select!` branch for a changed value that calls `presence_relays::apply`, re-subscribes (`subscribed = None`) and publishes at once. Update the call sites and the tests in `sync/presence_loop_tests.rs`, `presence_loop_relay_tests.rs`, `presence_loop_request_tests.rs`. The file is over 500 lines with a documented exception: add only the branch and the call, no new logic.
- [x] T008 [P] Tests for the follower in `sync/servers_follow_tests.rs` (injected clock, fake sinks): a wake with new lists calls `apply_relays` with the plan's map and sends the plan's Nostr set to the presence watch; a wake with unchanged lists does nothing; a failed apply is logged and returned as nothing (Constitution VII: a relay failure never fails the sync service).
- [x] T009 Create `sync/servers_follow.rs`: the follower loop. Wakes: session start and an explicit wake handle (`Notify`); the hourly tick for expiry arrives with T020, when there is something to expire. Each wake reads `servers::read`, computes `relay_plan`, applies `iroh_map` through `SyncNode::apply_relays`, and sends `nostr` over the presence watch. To feed `apply_relays` a map, split `ServerConfig::relay_mode()` in `sync/servers.rs` so that a function takes an "in use" URL list (the built-in ones keep their own `RelayConfig`, see the existing comment) and `relay_mode()` calls it. Make T008 pass.
- [x] T010 In `sync/service.rs` start the follower in the `select!` of `run`, create the Nostr watch (seeded with `deps.nostr_relays`) and the wake handle, add the wake handle to `SyncRuntime` in `sync/registry.rs`, and wake it from `applied_event_sink` when the applied `tables` contain `preferences` (today it reacts to `device_lists` and `admission_requests` only). Add a test in `sync/mod_tests.rs` or `service` tests: a `preferences` apply wakes the follower.
- [x] T011 In `sync/commands.rs` make `sync_servers_set` wake the follower through the registry and wait for that run, instead of calling `apply_relays` itself (keep the `lock_sync_servers` guard around the write). Update `sync/commands_tests.rs`. Correct the stale texts: the doc comment of `sync_servers_set`, the header comment of `src/components/settings/SyncServersGroup.vue` ("the Nostr-Relays when the vault is opened next"), the module doc of `sync/servers.rs`, and the matching description keys in `src/i18n/locales/de.json` and `en.json` if they say so (`settings.federation.servers.nostrDescription`).

**Checkpoint**: change the Nostr list on a running device, or let a changed list arrive by sync: the node and the presence client follow without a restart. PR B.

---

## Phase 3: User Story 1 - A relay-list change never cuts off a device that was offline (P1)

**Goal**: B, offline while A replaced a list, finds A and receives the list within 60 seconds.

**Independent test**: [quickstart.md](quickstart.md) step 2, the rows for US1 and SC-001/SC-002.

### Tests for User Story 1

- [x] T012 [P] [US1] Dial tests in `sync/endpoint_tests.rs`: (a) with `dial_relays` set, the address `connect_sync` uses holds the relay URLs of the list besides those the address names, without duplicates, and an address that names a relay keeps it; (b) a peer reached only through the list is a rig case (T016), not a Rust test: B on relay 2, A given only B's endpoint id and the list `{1, 2, 3}` connects; a list without B's relay fails (the S5 shape, so a change in iroh shows); the S9b shape (peer moved to another relay, list covers it) connects.
- [x] T013 [P] [US1] Tests in `sync/mod_tests.rs` for `reconnect_missing`: a listed device with no presence row is dialed at an address of its endpoint id from the device list; a listed device with a stored address is dialed at it; a connected device, this device and a device the list does not name are not dialed.
- [x] T014 [P] [US1] Grace tests in `sync/servers_grace_tests.rs` (extends T003): As built in PR C: the tests are in `servers_grace_tests.rs` (pure plan, hash, record merge) and `servers_grace_store_tests.rs` (storage, `store_change`, `applied_by_others`); the plan takes a `PlanInputs { grace, all_applied, home_missing, now_ms }`.
  - config hash: one fixed vector for `SHA-256("haex/sync-servers/v1" || 0x00 || join("\n", sorted_unique(nostr_relays)) || 0x00 || join("\n", sorted_unique(iroh_relays)) || 0x00 || join("\n", sorted_unique(disabled)))`, lowercase hex; entry order does not change it; switching a built-in server off does;
  - creating the record: a change that removes or switches off an iroh relay stores the iroh relays **before** the change and leaves `nostr` empty (and the reverse); an add-only change creates no record; `endsMs` = `startedMs` + 30 days; a second removing change merges the lists with the active record and restarts the clock; at most 20 entries per list on write;
  - guard (research R4, "Guard when the old set is dead"): with a live record and `home_missing` true, `iroh_map` is the record's `iroh` plus the effective iroh relays; with `home_missing` false it is the record's `iroh` alone;
  - `relay_plan` with a live record: `nostr` = effective + record's `nostr`; `iroh_dial` = effective + record's `iroh`; `iroh_map` = the record's `iroh` when it is not empty, else the effective set;
  - the record is not live once `endsMs` passed, once `all_applied`, or once no relay of it is outside the effective set;
  - `all_applied`: true only when every **other** device the effective device list names has a marker equal to the current hash; a removed device and this device do not count; a missing marker counts as not applied.
- [x] T015 [P] [US1] Follower tests in `sync/servers_follow_tests.rs` (extends T008): after applying a plan the follower writes this device's marker `sync.servers.applied.<device pubkey in lowercase hex>` with the current hash, and only when the stored value differs; with every other device's marker equal it clears the record; with an expired record it clears it; the dial relays of the node follow the plan's `iroh_dial`; the follower sets `home_missing` after the endpoint had no home relay for 60 seconds while the map was restricted (fake clock and a fake home-relay state), widens the map, and returns to the restricted map only while the grace period runs and an old relay answers again. As built in PR C: the follower takes a `Clock { now_ms, now }` so the tests move time; the home-relay state is a small `HomeWatch` in `servers_home.rs` with its own tests (`servers_home_tests.rs`). The marker is written only when another device is listed.
- [x] T016 [P] [US1] e2e scenario `scripts/e2e/scenarios/relay-list-change.test.ts` for US1 and SC-001/SC-002 using the helpers of `scripts/e2e/lib/group.ts` and `sync-flows.ts`, a local Nostr relay and local iroh relays (`scripts/e2e/lib/iroh-relay.ts` starts one per call): B offline, A replaces the iroh list, B starts with the old list and connects within 60 s and has the new list; the same for the Nostr list and for both; B's relays `{R2, R4}` against A's `{R1, R2, R3}`, ten runs, 10 of 10 connect; three devices with one offline; B offline past the grace period (clock moved) may fail to connect. A case where every old iroh relay is stopped while A replaces the iroh list: A has a home relay on a new relay within 90 s and B finds A through presence. Failures name what they saw: relay connections per relay, path kinds, the markers of every device, B's applied list. PR C adds the grace cases: `relay-list-grace.test.ts` (the tablet finds the laptop on the removed Nostr-Relay and the laptop ends the period once the tablet's marker arrives) and `relay-list-change.test.ts` clears the grace record before the laptop restarts so the second route stays isolated; the rig's `goOffline` clears it too. Written without a local run (the rig is blocked by the WebKitWebDriver mismatch); T022 stays open until the main CI shows them. Covered by the scenarios as of 2026-12-03: the offline tablet finds the laptop through the iroh list after the first relay went down and the laptop moved Nostr-Relay (US1), with ten iroh entries incl. a refusing one and a silent one. The remaining cases are in `scripts/e2e/scenarios/relay-list-change-iroh.test.ts`, `-both` and `-three` (2026-12-03, written without a local run, they run on main once merged): `relay-list-change-iroh` (the iroh list alone, overlapping, one relay removed), `relay-list-change-both` (both lists, found through the old relays kept in the grace period) and `relay-list-change-three` (three devices, one offline, finds either of the others). Not in the rig, on purpose: ten runs per case (each run starts two applications, ten runs per case would take a quarter of an hour on a shard; the second route is checked once per case, the dial logic by the Rust tests), a device offline past the grace period (the rig has no clock to move; the hint rule is `check:peers-lost`), and the home relay of a device after every old iroh relay stopped (nothing in the application reads it; the follower and home-watch Rust tests cover the R4 guard). Done as far as the rig can check.

### Implementation for User Story 1

- [x] T017 [US1] In `sync/endpoint.rs` add `dial_relays: Mutex<Vec<RelayUrl>>` to `Inner` with `SyncNode::set_dial_relays(Vec<RelayUrl>)`; make `connect_sync` merge them into the address with `EndpointAddr::with_relay_url` (only for the sync protocol; `dial_link` stays as it is). Log, once per new session, the path kinds that connected (relay or ip, selected marked) at `info` so the real-device run can read the route. Make T012(a) and (b) pass.
- [x] T018 [US1] In `sync/servers_grace.rs` implement `Grace { started_ms, ends_ms, nostr, iroh }` (JSON as in contracts/preferences.md: `startedMs`, `endsMs`, `nostr`, `iroh`), `GRACE_PERIOD` = 30 days as a constant, read/write through `storage::preferences` (key `sync.servers.grace`, invalid or missing reads as none and is logged once, invalid URLs dropped with `is_nostr_relay` / `is_iroh_relay`, at most 20 entries per list on write), the record merge, the live check, `config_hash`, the marker key and read/write, and `all_applied`. Complete `relay_plan` for a live record. Mark the last-writer-wins simplification with a `ponytail:` comment naming its ceiling (data-model.md). Make T014 pass. As built in PR C: the pure part is in `servers_grace.rs`, the preference storage (`read_grace`, `write_grace`, `clear_grace`, markers, `applied_by_others`) in `servers_grace_store.rs`.
- [x] T019 [US1] In `sync/servers.rs` `write` (called by `sync_servers_set`): inside the same transaction read the lists before the change, compute the effective sets before and after, and create or merge the grace record when a relay was removed or switched off (T018 helpers). Keep `own_card::refresh_quietly` as it is: the card still carries the effective Nostr relays only (research R12). Test in `sync/servers_tests.rs`. As built in PR C: the record is created in `servers_grace_store::store_change`, which `sync_servers_set` calls instead of `servers::write` (the shared `servers::write` also serves joins and imports, which must not start a grace period). **Deviation:** no record is created when the effective device list names no other device, because nobody can be left behind; this keeps a vault of one device and a vault in setup free of a 30-day record.
- [x] T020 [US1] In `sync/servers_follow.rs` read the grace record and the markers, compute `all_applied` from the effective device list (`read_roster` or `device_list::effective`), apply the plan (`iroh_map` through `apply_relays`, `iroh_dial` through `set_dial_relays`, `nostr` through the watch), write this device's marker, and clear an ended record. Track the endpoint's home-relay state (`Endpoint::home_relay_status`, exposed through a small accessor on `SyncNode` in `sync/endpoint.rs`) and pass `home_missing` = no home relay for 60 seconds while the map is restricted; wake the loop when that state changes. Wake sources stay as in T009; the hourly tick covers expiry. Make T015 pass. As built in PR C: the follower also wakes on a change of `device_lists` (a device joins or leaves), and the endpoint's home relay is polled every 15 s while the map is restricted (`HomeWatch`) instead of a separate watcher task; the hourly tick covers expiry.
- [x] T021 [US1] In `sync/mod.rs` change `reconnect_missing` to walk the effective device list: dial the stored `endpoint_addr` of a device that has one, otherwise `EndpointAddr::new(endpoint_id)` (the relays come in through T017); keep skipping this device, connected devices and devices the list does not name; keep the candidate dials. Make T013 pass. Confirm that nothing in this path raises an error toast for an unreachable peer (FR-009): the dial failure stays an `info` log.
- [x] T022 [US1] Run T016 on the rig and fix what it shows. Do not weaken a case to make it pass; if iroh behaves differently from the evidence, add the case to `evidence/relay-dial/` and update spec.md Background. Done 2026-12-03 for the cases of T016 that exist: Main CI run 47024547829 (2026-12-03): `relay-list-grace`, `relay-list-change` and `relay-list-phase-out` green on both desktop shards and on Android.

### Standing hint for User Story 1.4 (FR-007, SC-005)

- [x] T023 [P] [US1] Tests in `scripts/check-peers-lost.ts` for `peersLost(devices, nowMs, sessionStartMs)`: no hint within 10 minutes of the session start; no hint while any other device without a `problem` is `online`; the hint when the later of the device's `lastSeen` and the session start is more than 10 minutes ago for every other device; no hint for a vault of one device; a device with a `problem` is not "not found".
- [x] T024 [US1] Create `src/lib/sync/peersLost.ts` (pure, no Vue imports) and make T023 pass. Wire `check:peers-lost` (T002).
- [x] T025 [US1] In `src/stores/syncDevices.ts` add a clock that ticks every 30 seconds while the store is in use and the session start (the time the store initialised), and expose `peersLost` computed from `peersLost.ts`. The store holds the clock (`now`), the session start (the time the store was created) and `peersLost`; the clock starts with `startListening` and stops with `stopListening`.
- [x] T026 [US1] Show the notice in the devices view (find the component that lists `VaultDevice`s through `useSyncDevicesStore`): title, body and link to the server settings per [contracts/ui.md](contracts/ui.md), test id `devices-peers-lost-hint`, not a toast and not dismissible. Add the three `settings.devices.peersLost.*` keys to `src/i18n/locales/de.json` and `en.json` (no `<…>` in messages). As built: the notice sits above the device list in `FederationView.vue`. The server lists are on the same page, so the link is a button that scrolls to them instead of a route (`settings-sync-servers`), test id `devices-peers-lost-action`.
- [x] T027 [US1] Extend the rig scenario (T016): one of two devices switched off for 10 minutes (clock moved), the hint shows on the other with the link; adding a server and bringing the device back removes it. Run `nix develop --command pnpm check:peers-lost`. Open after the hint PR: the rig has no clock to move, so the scenario would wait 11 real minutes on a shard; the rule itself is covered by `check:peers-lost`. Dropped on purpose (operator, 2026-12-02): no rig scenario, because 11 real minutes on a shard cost more than they show and a test-only threshold would change product code for a test. T044 (real devices on different networks) is where the hint is seen in the real window.

**Checkpoint**: US1 works alone. PRs A and C.

---

## Phase 4: User Story 2 - A relay that is down does not slow or block connecting (P2)

**Goal**: bad entries in the list cost nothing.

**Independent test**: [quickstart.md](quickstart.md) step 1 (dial) and the rig case for US2/SC-003.

- [x] T028 [P] [US2] Tests in `sync/endpoint_tests.rs`, relay-free: an address built with ten relay URLs, a URL of a stopped relay and a TEST-NET-1 URL (`192.0.2.1`) holds all of them without error and without duplicates, and the merge itself takes no network. The timing and connection cases are T029.
- [ ] T029 [P] [US2] Rig case in `scripts/e2e/scenarios/relay-list-change.test.ts`: a list with a stopped relay (`IrohRelay.stop()`), a relay that never answers and the peer's relay; the connection time compared with the same run without the bad entries differs by no more than 2 s (SC-003); the failure message prints both times. As built the bad entries are in `relay-list-change` (US2 shape); the 2 s comparison is not checked in the rig (see the scenario header) and stays with the real-device run (T044). Open until that.
- [x] T030 [US2] Verify and adjust in `sync/endpoint.rs`: dials to one device are not multiplied by the relay count (the `dialing` set is keyed by the address as given to `dial`, before the relays are merged); a dial that is waiting on dead relays does not hold up dials to other devices. Add a test for the second point to `sync/endpoint_tests.rs`.
- [x] T031 [US2] Check what the longer relay lists do to `MemoryLookup` (`add_endpoint_info` merges or replaces?): read the iroh 1.3 source and add a test that a stale relay URL left from an earlier dial does not break a later one (the S9a shape in reverse). If it grows without bound, bound it in `connect_alpn` and note the ceiling with a `ponytail:` comment. Result: iroh 1.3.0 accumulates addresses, relay URLs included, per endpoint; it is bounded by the relays that were ever listed, so no code and no test were needed.
- [x] T032 [US2] Run T028 and T029 and fix what they show. Result: T028 passes in the Rust suite; the six relay-list rig scenarios (`relay-list-change`, `-change-iroh`, `-change-both`, `-change-three`, `-grace`, `-phase-out`) pass on desktop and on Android in the main run of 2026-12-04. The 2 s comparison of T029 is not part of this and stays with T044.

**Checkpoint**: US1 and US2 together are the second route, proven against bad entries.

---

## Phase 5: User Story 3 - A removed relay is visibly phased out, and can be ended at once (P3)

**Goal**: the person sees what is kept and can cut a relay off immediately.

**Independent test**: [quickstart.md](quickstart.md) step 2, the US3 rows.

### Tests for User Story 3

- [x] T033 [P] [US3] Tests in `sync/commands_tests.rs` for [contracts/tauri-commands.md](contracts/tauri-commands.md): `sync_servers_grace_get` returns `null` without a live record, otherwise the record's lists **minus** the effective set and `endsAtMs`, never both lists empty; `sync_servers_end_grace(kind, url)` removes the relay from its list, clears the record when no relay outside the effective set is left, wakes the follower and returns after that run (the relay set of the node changed); a relay that is not phased out gives `InvalidInput` with `this server is not being phased out`. As built: the command logic is `servers_grace_store::live_phased_out` and `end_relay`, tested in `servers_grace_store_tests.rs` (the commands need a Tauri `State`); `servers_follow_tests.rs` checks that ending a relay takes it out of the plan at once.
- [x] T034 [P] [US3] Tests for the grace entries in `src/lib/sync/serverEntries.ts` as a node check (add to an existing `scripts/check-*.ts` for that file or create `scripts/check-server-entries-grace.ts` and a `check:` script): a phased-out relay is not listed twice, a relay that is back in the list is not shown as phased out. In `scripts/check-settings.ts`. A built-in server that is switched off stays listed and also shows as phased out (it still receives connections until the period ends); only a relay that is listed and switched on is left out.
- [x] T035 [P] [US3] Rig case in `scripts/e2e/scenarios/relay-list-change.test.ts`: A removes a relay; its row shows in the settings with the end date and the end-now button; ending it leaves no connection from any device to that relay. For the count on the relay's side, check whether `iroh-relay` writes per-connection lines to the log that `startIrohRelay` already keeps; if it does not, enable its metrics on a free port in `relayConfig` (`scripts/e2e/lib/iroh-relay.ts` disables them today because of a fixed port) and read the connection counter. Also: every other device applies the list and the record is gone on every device without a person acting (US3.3). PR D adds `relay-list-phase-out.test.ts`: the row shows with the old relay and the end date, the button ends it, row and record are gone. The count of connections on the relay's side is not checked: `iroh-relay` writes no per-connection line the rig can read without its metrics. T035 and T041 stay open until the main CI ran the scenario. Done 2026-12-03: Main CI run 47024547829 (2026-12-03): `relay-list-grace`, `relay-list-change` and `relay-list-phase-out` green on both desktop shards and on Android.

### Implementation for User Story 3

- [x] T036 [US3] In `sync/commands.rs` add `sync_servers_grace_get` and `sync_servers_end_grace(kind, url)`; export `ServersGrace { endsAtMs, nostrRelays, irohRelays }` with `ts-rs` to `src/types/bindings/`; register both in the Tauri handler list; run `nix develop --command pnpm generate:ts-types`. Make T033 pass. `ServerKind` is exported as well; both commands take `(kind, url)` as plain arguments.
- [x] T037 [US3] In `useSync()` add `syncServersGraceGetAsync` and `syncServersEndGraceAsync` wrappers (find the composable with `syncServersGetAsync`).
- [x] T038 [US3] In `src/lib/sync/serverEntries.ts` add the phased-out entries (read-only, with the end date); make T034 pass.
- [x] T039 [US3] In `src/components/settings/ServerList.vue` (Nuxt auto-imports it as `SettingsServerList`, the name `SyncServersGroup.vue` uses) add the read-only "phasing out" section below the person's list (URL, `phasingOutUntil` with the date, an end-now button), test ids `settings-servers-<kind>-phasing-out` and `settings-servers-<kind>-phasing-out-end`; the section does not exist when nothing is phased out. Wire it in `src/components/settings/SyncServersGroup.vue`: load the grace with the lists, reload on `onVaultTablesChanged(['preferences'])` (already there) and with a timer at the end date; a failed end-now is `toast.error`, a success has no message. The end-now button goes through the new guardrail action `settings.sync.servers.endGrace` (the templates may not write outside the action catalog), like `settings.sync.servers.set`.
- [x] T040 [US3] Add the `settings.federation.servers.phasingOut`, `phasingOutUntil` and `endNow` keys to `src/i18n/locales/de.json` and `en.json` as in contracts/ui.md ("Nostr-Relay" / "iroh-Relay", never a bare "Relay"; no `<…>`). Plus `endNowLabel` for the button's accessible name.
- [x] T041 [US3] Run T035 and fix what it shows. Done 2026-12-03. The first Android run of `relay-list-phase-out` failed because the scenario also removed the phone rig's iroh relay (second record entry); fixed in the scenario (#1235 and a parallel fix), the product was right.

**Checkpoint**: all three stories work. PR D.

---

## Phase 6: Polish and cross-cutting

- [x] T042 [P] Amend spec 024 in `specs/024-own-device-sync/spec.md` (FR-007, FR-008, FR-010) and `research.md` (R6, R7) with a short "amended by 105" note each: lists apply at runtime including on arrival, the second route, the grace period, no wire change. Keep the German spec text as it is; add the note in English.
- [x] T043 [P] Check the user-facing texts the settings show about servers (`settings.federation.servers.*` descriptions) still describe the behavior, in both languages. Result: the descriptions ("Gilt sofort") still hold; `nostrNone` and `irohNone` now say that devices lose each other only once the servers being phased out end.
- [ ] T044 Real-device run, [quickstart.md](quickstart.md) step 5, desktop and Android on different networks with the public defaults. Write the outcome into `specs/105-relay-list-resilience/evidence/real-devices/README.md` (date, networks, app versions, per step what the log lines of T017 and the follower showed) and decide the open question (Nostr presence reduced later or not) in a line there. This task stays open until a person did it.
- [ ] T045 Before handing off each PR: `nix develop --command pnpm typecheck`, `pnpm lint`, `pnpm lint:rust`, `pnpm exec prettier --write` on every changed Markdown/JSON/Vue/TS file, `pnpm check:peers-lost`, the targeted `cargo test` filters of that PR, and `pnpm test:e2e --grep relay-list-change` for the PRs that touch the dial or the follower. Report what ran and what could not.
- [x] T046 After the last PR is merged, check the main CI for the new scenario (e2e runs on `main` only) and read the failure material of any red run before calling the spec done. Checked 2026-12-03: Main CI run 47024547829 (2026-12-03): `relay-list-grace`, `relay-list-change` and `relay-list-phase-out` green on both desktop shards and on Android. Other red jobs in that run (`wallet-add-from-files`, `sync-link`) are not spec 105. The spec is not Done until T044 happened.

---

## Dependencies and order

```text
T001, T002 ─────────────────────────────┐
Phase 2 (T003 ‥ T011) ──────────────────┼──► Phase 3 US1 ──► Phase 4 US2
                                         │                 └► Phase 5 US3 (needs T018, T020)
                                         └──► T023 ‥ T027 (hint) needs only T002
Phase 6: T042, T043 any time after Phase 2; T044 after T022; T045/T046 per PR
```

- T004 before T009; T006 before T007; T009 before T010 and T011.
- T017 and T021 give the second route and need no grace code; they are PR A and can ship before C.
- T018 before T019 and T020; T019 and T020 before T022.
- US3 needs T018 and T020; US2's tests need T017.
- `[P]` tasks inside a phase touch different files; the test tasks of a story can be written together.

## Parallel example (User Story 1, tests)

```text
T012 sync/endpoint_tests.rs     T013 sync/mod_tests.rs
T014 sync/servers_grace_tests.rs  T015 sync/servers_follow_tests.rs
T016 scripts/e2e/scenarios/relay-list-change.test.ts  T023 scripts/check-peers-lost.ts
```

## Implementation strategy

1. **PR B first** (Phase 2): it fixes a gap that exists today (lists received by sync are not applied) and is the base of
   the marker. It can merge on its own.
2. **MVP = PR A** (the second route, T012–T017, T021, T028–T032): a device finds a peer through the list when only one
   list changed, with no grace logic. This already covers the single-list change the operator asked about first.
3. **PR C** adds the grace period and the marker for the case where both lists change, then the hint.
4. **PR D** makes it visible and endable.
5. **PR F** is the real-device run and the 024 amendment; the spec is not Done until T044 happened.

Each slice stays below the size where a PR becomes hard to review; if T017–T021 grow past about 600 net lines, split
the reconnect change (T021) into its own PR.
