# Poisoned locks are recovered and logged, except locks of vault state

Status: accepted
Date: 2026-12-22

## Context

A `std::sync::Mutex` or `RwLock` is poisoned when a thread panics while holding it. The backend handled this in three
ways at once (issue #1336, RULE-8): about 470 sites took the value silently (`unwrap_or_else(PoisonError::into_inner)`),
six modules had their own copy of a `fn lock` helper doing the same, and 19 sites in `remote_storage/` panicked again
(`.lock().expect("…")`). The silent sites leave no trace of the first panic, and the panicking sites turn one failure into
a chain of them.

Most locks guard state that a later call can use as it is: a map of running tasks, upload sessions, caches, a `Copy`
phase, or `()` around work whose consistency the database transaction already ensures. A few locks guard state whose
half-changed form would be written into the vault or used to sign and verify what other devices accept.

## Decision

**A poisoned lock is taken again and logged, unless half-changed state behind it could corrupt the vault; then the call
fails and the window asks for a restart.** Every lock is taken through `src-tauri/src/locks.rs`:

- `lock_or_recover`, `read_or_recover`, `write_or_recover`: a poisoned lock is used as it is. The first time a call site
  meets a poisoned lock in a process, one `WARN` line naming the source location goes to the diagnostic log (spec 098,
  shown on "Meldungen"). No banner.
- `lock_or_fail`, `read_or_fail`, `write_or_fail`: a poisoned lock ends the call with `LockPoisoned`, which becomes
  `HaexError::LockPoisoned`. One `ERROR` line per call site goes to the log, and the event `haex:internal-error` makes
  the window show the toast "Interner Fehler – bitte die App neu starten" / "Internal error – please restart the app"
  with the fixed id `internal-error-restart`.

The call site is the caller's source location (`#[track_caller]`), so no site has to name itself.

These locks are taken with the failing variants:

| Lock                        | File                                  | Why                                                                                          |
| --------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------- |
| `AppState::active_instance` | `src-tauri/src/state.rs`              | The open vault's handle: its database and keys.                                              |
| `DeviceSigner` state        | `src-tauri/src/sync/column_signer.rs` | The own device signing key and the trusted signers that sign and verify every synced column. |
| The signer registry         | `src-tauri/src/sync/column_signer.rs` | Which signer belongs to which open store.                                                    |

Two locks of native speech engines also stay unused once poisoned, without the restart toast: the Qwen3-TTS engine
(`src-tauri/src/tts/qwen/mod.rs`) and the Parakeet recognizer (`src-tauri/src/stt/sherpa.rs`). A panic in the middle of
a generation can leave the engine in a state that must not be called again, so every later call to that engine instance
fails. A newly loaded engine (after choosing another model, or a restart) works again. The vault is not affected.

A lock joins the list when a panic between two of its updates could leave state that is then written to the vault, or
used to sign, verify or encrypt vault data. Its PR updates this table.

`std::sync::PoisonError::into_inner` becomes a `disallowed-methods` entry in `src-tauri/clippy.toml` pointing to this
ADR once the existing sites are migrated; only `locks.rs` takes a poisoned value, with a narrow `#[allow]`.

## Consequences

- A panic that poisons a lock is visible in the diagnostic log once per site, without flooding it.
- A poisoned lock of vault state stops further use of that state until the app restarts, instead of writing on with it.
- New code that recovers a poisoned lock by hand fails clippy.
