# Quickstart: validating linking transfer visibility and resilience

Prerequisites: a worktree with `nix develop --command pnpm install --frozen-lockfile`; for Rust, cargo through
`nix develop --command scripts/with-nix-host-bridge.sh cargo ...` with targeted tests only (`-j 4`). Contracts:
[tauri-commands](contracts/tauri-commands.md), [wire](contracts/wire.md), [ui](contracts/ui.md); stored data:
[data-model](data-model.md).

## Automated

| Check                                                                                                                 | Where                                                                                                      | Proves                     |
| --------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------- |
| `sizeText`, unknown/empty total, kB below 1 MB                                                                        | `scripts/check-link-progress.ts` (Node check)                                                              | FR-001, FR-003, edge cases |
| Speed absent while unmeasured and after a stall                                                                       | existing `transferSpeed` checks, extended with the link's call pattern                                     | FR-002, SC-001             |
| Path classification (IPv4/IPv6 private, ULA, link-local, loopback, public, relay, none)                               | `sync/link/path_tests.rs`                                                                                  | FR-005, FR-007             |
| Path follows a change relay → direct                                                                                  | two-device harness with a test relay                                                                       | FR-006                     |
| Both devices' progress agrees: the main device never above the new device, difference at most one percent or one page | `sync/link/progress_sync_tests.rs`, e2e link scenario                                                      | FR-019, SC-007             |
| Cut at: before the plan / between pages / after the last page; then resume                                            | `sync/link/resume_*_tests.rs` on `sync/test_support.rs`                                                    | FR-010 to FR-012, SC-003   |
| A page sent twice is stored once                                                                                      | `resume_join_tests.rs`                                                                                     | FR-012                     |
| Wrong MAC, unknown link id, old record, wrong endpoint, malformed vector: connection closed with no message           | `resume_host_tests.rs`                                                                                     | FR-013, wire refusal       |
| Three refusals end the pause                                                                                          | `resume_loop_tests.rs`                                                                                     | FR-013                     |
| Cancel on either side removes the vault / the record; nothing is left                                                 | `join_resume_tests.rs`, `paused_tests.rs`                                                                  | SC-006                     |
| Retention: a record older than 24 h is dropped and refused                                                            | `pending` tests with an injected clock                                                                     | FR-014                     |
| e2e: info shows `local` for two devices of the rig, `relay` when direct is blocked                                    | existing rig, new scenario                                                                                 | SC-002                     |
| The permission decision: granted, denied, not required; no stored flag                                                | `local_network_tests.rs`                                                                                   | FR-021, FR-024             |
| The manifest declares `ACCESS_LOCAL_NETWORK` for `targetSdk` 37 and up                                                | check next to `scripts/check-android-versions.ts`                                                          | FR-020                     |
| The info shows the blocked state only for a relay path with the permission denied                                     | `scripts/check-connection-info.ts`                                                                         | FR-022                     |
| The relay reason line names the permission state, and no address                                                      | `link/path_log_tests.rs`                                                                                   | FR-009, FR-023             |
| e2e: break the connection mid-transfer, wait, observe `paused`, then `transferring`, then `done`                      | `sync-link-pause`, `sync-link-restart` (a debug build holds each page back, `HAEX_E2E_LINK_PAGE_DELAY_MS`) | US3, SC-003, FR-015        |

Frontend: `pnpm lint`, `pnpm typecheck`, `pnpm format:check` (all through `nix develop --command`). Rust: `cargo fmt
--check`, `cargo clippy` and the targeted tests above.

## Manual (phone; the rig has no standby)

1. **M1, size, speed, squirrel.** Link a phone to a main device with a vault of a few hundred MB. Both screens show the
   percent, "x of y MB", the speed and the squirrel; the squirrel is gone at the end. (US1)
2. **M2, info.** Open the info during the transfer on both devices; note `local`, `internet` or `relay (host)`. Repeat
   with the phone on mobile data. (US2, SC-002)
3. **M3, standby.** Start the transfer, switch the screen off for 10 minutes, switch it on. The new device shows
   "paused" and then continues by itself; the main device shows "paused" in between; the vault ends complete. Compare
   the bytes sent with the vault's size. (US3, SC-003, SC-005)
4. **M4, cancel while paused**, on the phone and, in a second run, on the main device. Nothing stays. (SC-006)
5. **M5, restart (stage E).** Pause, close the app from the task list, open it: the start page lists the paused vault;
   continue with the passphrase. (FR-015)
6. **M6, measurement (stage C).** Two devices on one Wi-Fi, a vault of known size. Read the diagnostic log of both
   (path and time to direct, receive wait against apply time) and note the speed; record the figures in `research.md`
   as R2a and fix SC-004's target. (US4)

7. **M7, local network permission (stage C2).** Android 17 phone, a fresh install of the release-signed build, a
   desktop on the same Wi-Fi. Start a link: the app explains and asks before it dials; allow it: the info says
   `local` within 5 seconds, and the speed is noted for SC-004. Repeat with a fresh install and "not now" / "don't
   allow": the link completes through the relay and the info says why and opens the settings; grant it there: the
   path moves to `local` (scenario 6). Do the same for the start of the synchronization of own devices. Without a
   release build, a debug build installed beside it works (it has another package name). (FR-020 to FR-023, SC-008)

## Expected outcomes

The spec's success criteria SC-001 to SC-008; SC-004's MB/s is set by M6 and, once the local network is allowed, by M7.
