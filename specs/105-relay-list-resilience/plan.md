# Implementation Plan: Own devices keep finding each other when a relay list changes

**Branch**: `docs/105-relay-list-resilience` | **Date**: 2026-12-01 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from [`spec.md`](spec.md). Evidence: [`evidence/relay-dial/README.md`](evidence/relay-dial/README.md).

## Summary

Two devices of one vault must still meet after one of them changed the Nostr or iroh relay list while the other was
offline. The plan adds a second route next to Nostr presence and keeps the old relays alive for a limited time:

1. **Dial through the list.** Every dial to a listed device carries all iroh relays in use as extra relay URLs, next to
   what presence told. Devices the list names but presence never reported are dialed too (the endpoint id comes from
   the device list). No wire change.
2. **Grace period.** When a change removes a relay (or switches one off), the old relay sets are kept in a synced
   record for 30 days. During that time the device keeps publishing and listening on the old Nostr relays and
   restricts its iroh endpoint to the old relay set, so its home relay is always one an unapplied peer still tries.
3. **Applied marker.** Each device writes a small synced marker with the hash of the list it runs on. When every
   other listed device carries the current hash, the grace period ends by itself. The person can end it earlier, per
   relay.
4. **Apply on arrival.** A list that arrives by sync is applied to the running endpoint and to the presence client at
   once, not only after a restart or a local save. Without this, the marker would be a lie and the whole design would
   not close the gap.
5. **Visible in the UI.** Phased-out relays show in the server settings with their end date and an "end now" button;
   the devices view shows a standing hint when no peer was found for 10 minutes.

## Technical Context

**Language/Version**: Rust 2021 (src-tauri, the app's pinned toolchain), TypeScript + Vue 3 / Nuxt (src), Node via the
Nix devShell

**Primary Dependencies**: existing only: `iroh` 1.x (`Endpoint`, `EndpointAddr`, `RelayMap`, `MemoryLookup`),
`nostr-sdk` (`Client::add_relay` / `remove_relay`), `sha2`, `serde_json`, `haex_crdt`, `ts-rs`, `vue-sonner`. No new
crate. `iroh`'s `test-utils` dev feature was tried and rejected (R9): it adds about 430 lines and dozens of crates to `Cargo.lock`.

**Storage**: two new vault-wide preference keys (`sync.servers.grace`, `sync.servers.applied.<device>`), synced like the
other `sync.servers.*` keys. No migration, no new table ([data-model.md](data-model.md)).

**Testing**: `cargo test` for the pure decisions and the two-node dial; the e2e rig (`scripts/e2e`, local Nostr and iroh
relay, several devices) for the user stories; a real-device run on phone and desktop ([quickstart.md](quickstart.md)).

**Target Platform**: desktop (Linux, macOS, Windows) and Android with the same code; nothing platform specific.

**Project Type**: desktop and mobile app (Tauri), Rust backend with a Vue frontend.

**Performance Goals**: a dial with ten relay URLs adds no noticeable time (measured: S8); the follower does one config
read and at most one relay diff per trigger.

**Constraints**: a relay that is down never blocks local work (Constitution VII); no error toast for an unreachable
peer (FR-009); no wire or protocol bump: devices of other versions keep working and simply never write a marker.

**Scale/Scope**: 3 to 10 devices per vault, at most 10 relays per kind (`MAX_SERVERS`), at most 20 kept for the grace
period.

## Constitution Check

Checked against `.spaex/constitution.md` (the `.specify/memory/constitution.md` file is the unfilled template).

| Rule                                                            | Verdict | Note                                                                                                                                                                                                      |
| --------------------------------------------------------------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Author in a repository-local worktree on a topic branch         | pass    | `.worktrees/105-relay-list-resilience`, branch `docs/105-relay-list-resilience`; implementation goes into new worktrees per PR                                                                            |
| Test code in files separate from production code                | pass    | every new module gets a `*_tests.rs` (Rust) or `*.test.ts` file                                                                                                                                           |
| 500 LoC boundary for hand-maintained files                      | pass    | new logic lives in new modules (`servers_grace.rs`, `servers_follow.rs`, `presence_relays.rs`); `endpoint.rs` and `presence_loop.rs` already carry a documented exception and only gain call sites        |
| graphify-first: extend instead of a parallel implementation     | pass    | candidates found and reused: `servers.rs` (`ServerConfig`, `diff_relays`), `SyncNode::apply_relays`, `reconnect_missing`, `SettingsServerList`, `useSyncDevicesStore`; nothing is duplicated (R1, R7, R8) |
| UI feedback without inline status lines                         | pass    | the phase-out rows and the hint are standing states; a failed end-now is a `toast.error`; no save button, no success line                                                                                 |
| Run tooling through `nix develop`                               | pass    | commands in the quickstart use `nix develop --command`                                                                                                                                                    |
| Conventional Commits, no squash, PR for main                    | pass    | one PR per stage ([Delivery](#delivery-stages))                                                                                                                                                           |
| No agent attribution, no local absolute paths in the repo       | pass    | paths in the spec files are repository-relative                                                                                                                                                           |
| Cross-repo references pin an immutable revision                 | pass    | the only external reference is `iroh` 1.3.0 (source of the evidence and the home-relay finding in R4), pinned by version                                                                                  |
| Features work on every device and OS                            | pass    | no OS specific code; the real-device check covers desktop and Android                                                                                                                                     |
| UI texts say "Nostr-Relay" / "iroh-Relay", never a bare "Relay" | pass    | keys in [contracts/ui.md](contracts/ui.md)                                                                                                                                                                |
| Specs in English                                                | pass    |                                                                                                                                                                                                           |

No violations; Complexity Tracking is empty.

**Re-check after design (Phase 1)**: unchanged. The one point that needed thought is `presence_loop.rs`, already over
500 lines with a documented split plan. The runtime relay change is a 15-line call into the new `presence_relays.rs`,
so the file does not grow in substance.

## Project Structure

### Documentation (this feature)

```text
specs/105-relay-list-resilience/
├── plan.md              # this file
├── research.md          # decisions R1-R10, with alternatives
├── data-model.md        # the two preference records and the derived relay plan
├── quickstart.md        # runnable checks per user story and success criterion, plus the real-device run
├── contracts/
│   ├── preferences.md   # JSON shapes, writers, hash
│   ├── tauri-commands.md
│   └── ui.md            # rows, hint, i18n keys
├── evidence/relay-dial/ # measurements (done)
└── tasks.md             # created by /speckit-tasks
```

### Source Code (repository root)

```text
src-tauri/src/sync/
├── servers.rs               # extend: ServerConfig stays; write() records the grace; read_grace()
├── servers_grace.rs         # NEW: Grace record, relay plan, config hash, marker read/write (pure + storage edge)
├── servers_follow.rs        # NEW: the follower loop: read, plan, apply to node and presence, write marker, prune
├── servers_grace_tests.rs   # NEW
├── servers_follow_tests.rs  # NEW
├── presence_relays.rs       # NEW: add/remove Nostr relays on a running client (diff)
├── presence_relays_tests.rs # NEW
├── endpoint.rs              # extend: dial_relays on SyncNode, merged into every sync dial; log the path kinds
├── presence_loop.rs         # extend: take a watch of Nostr relays instead of a fixed list
├── mod.rs                   # extend: reconnect_missing dials every listed device
├── service.rs               # extend: start the follower, feed it from the applied sink
└── commands.rs              # extend: new sync_servers_grace_get and sync_servers_end_grace; set wakes the follower

src/
├── components/settings/SyncServersGroup.vue   # extend: grace rows and end-now
├── components/settings/ServerList.vue         # extend: a read-only "phasing out" section (auto-imported as SettingsServerList)
├── lib/sync/serverEntries.ts                  # extend: grace entries
├── lib/sync/peersLost.ts                      # NEW: pure decision for the hint
├── stores/syncDevices.ts                      # extend: ticking clock for the hint
└── i18n/locales/{de,en}.json                  # extend

scripts/check-peers-lost.ts                      # NEW: node --test for peersLost.ts, `pnpm check:peers-lost`
scripts/e2e/scenarios/relay-list-change.test.ts  # NEW: user stories 1 to 3 on the rig
```

**Structure Decision**: extend the existing sync module and settings components; the new Rust files each own one reason
to change (the grace data, the follower that applies it, the Nostr relay diff). The follower is the only place that
decides what the node and presence run on; commands and the applied sink only wake it.

## Delivery stages

Each stage is one PR, mergeable alone and green.

1. **A. Dial through the list** (US2, SC-002/SC-003 in part): `dial_relays` on the node, `reconnect_missing` over the
   device list, path-kind log line. Delivers the second route without any grace logic; the iroh list is read as today.
2. **B. Apply on arrival** (prerequisite of C): follower loop, runtime Nostr relay changes, iroh map on sync arrival,
   still without grace. Closes the "applied only after restart" gap on its own.
3. **C. Grace period and marker** (US1, SC-001/SC-002/SC-004): the two preference records, relay plan, early end,
   `sync_servers_end_grace`.
4. **D. Settings UI** (US3, SC-004): grace rows, end now, i18n.
5. **E. Standing hint** (FR-007, SC-005): `peersLost`, devices view.
6. **F. Real-device run and spec 024 amendment**: results into `evidence/`, amend 024 FR-007/FR-008/FR-010 and R6/R7,
   decide whether Nostr presence could be reduced (spec 105 Clarifications).

A and B can land in either order; C needs B; D needs C; E is independent of C and D.

## Complexity Tracking

None. The only place that looks heavier than needed, the marker per device, replaces a signal channel the spec left
open, and uses the same synced preferences the lists themselves travel in (R5).
