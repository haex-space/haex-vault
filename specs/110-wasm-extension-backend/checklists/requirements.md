# Specification Quality Checklist: An extension can ship a backend (WebAssembly, phase 1)

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-04
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [ ] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- **Written for non-technical stakeholders** stays unchecked on purpose. The readers of this spec are the operator and
  extension authors, and the feature's surface is a file format and a call contract, so the spec has to name "a
  WebAssembly component", "JSON" and the call names. Sibling specs (for example 108) are written the same way.
  The runtime library, the compiler settings, the interface description language and the file layout are not named;
  those belong to the plan.
- The fixed default limits are given as orders of magnitude in the assumptions and fixed in planning. They are
  starting values, not measured.
- The Android size cost of the runtime is measured on desktop only (about 6 MB, see the design doc); SC-008 makes the
  Android check part of closing this phase.

## Coverage of the finished work (T059)

Each requirement and success criterion against the test that holds it. Tests are under
`src-tauri/src/extensions/` and run with `cargo test --lib extensions::backend` (and the files named).

| Requirement or criterion                | Held by                                                                                                     |
| --------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| FR-001, FR-002 block in the bundle      | `bundle/manifest_tests.rs`, `backend/bundle_roundtrip_tests.rs`                                             |
| FR-003 refusal at install               | `backend/install_check_tests.rs`, `registry/install_tests.rs` (module `backend`), the format's own vectors  |
| FR-004 signature covers the component   | `backend/source_tests.rs` (changed byte, swapped file)                                                      |
| FR-005 frame calls its backend          | `bridge/backend_call_tests.rs`                                                                              |
| FR-006 fresh instance per call          | `backend/invoke_tests.rs` (counter), `backend/fixtures_tests.rs`                                            |
| FR-007 one entry point                  | `backend/runtime_tests.rs` (a component that does not fit the world is refused)                             |
| FR-008 to FR-010 one generic host call  | `backend/host_call_tests.rs`, `bridge/backend_methods_tests.rs`                                             |
| FR-011 to FR-013 rights and identity    | `backend/host_call_tests.rs` (foreign table with and without a grant, a parameter naming another extension) |
| FR-014 bounds                           | `backend/bounds_tests.rs`                                                                                   |
| FR-015 a request changes no limit       | `backend/bounds_tests.rs` (last test), `backend/install_check_tests.rs`                                     |
| FR-016 failure stays inside             | `backend/isolation_tests.rs`, `backend/invoke_tests.rs` (trap, then the next call works)                    |
| FR-017 typed error classes              | `backend/error_tests.rs`, `backend/invoke_tests.rs`, `bridge/backend_call_tests.rs`                         |
| FR-018 concurrency and queue            | `backend/scheduler_tests.rs`, `backend/isolation_tests.rs` (flood)                                          |
| FR-019 size limits                      | `backend/invoke_tests.rs` (payload, result)                                                                 |
| FR-020 update, disable, removal         | `backend/lifecycle_tests.rs`, `backend/gate_tests.rs`                                                       |
| FR-021 log                              | `backend/log_tests.rs`                                                                                      |
| FR-022 no cost without a backend        | `host_tests.rs`, `bridge/backend_call_tests.rs`, `backend/lifecycle_tests.rs`, `backend/source_tests.rs`    |
| FR-023 no waiting for a prompt          | `backend/host_call_tests.rs` (prompt ends the call), `backend/invoke_tests.rs` (rule of research R7)        |
| FR-024 no recursion                     | `backend/host_call_tests.rs`, `bridge/backend_methods_tests.rs`                                             |
| FR-025 parity with the frame            | `bridge/backend_methods_tests.rs`, `backend/host_call_tests.rs` (every method, grant cases)                 |
| FR-026 bounded host calls               | `backend/host_runner_tests.rs`                                                                              |
| FR-027 end of the vault session         | `backend/gate_tests.rs` (`cancel_all`), `backend/close_tests.rs`; per-kind ends: see research R14           |
| FR-028 waiting for the user             | `backend/host_runner_tests.rs`, `backend/user_wait_tests.rs`, `bridge/blocking_tests.rs`                    |
| FR-029 frame close ends the call        | `backend/invoke_tests.rs` (`a_loop_ends_cancelled_within_a_tick_when_its_frame_closes`)                     |
| FR-030 the question, keepable kinds     | `commands/frames_close_tests.rs`, `scripts/check-extensions-background.ts` (guard result, choices)          |
| FR-031 list, end, ends with the vault   | `background_tests.rs`, `commands/background_tests.rs` (list, end), `background_tests.rs` (vault close)      |
| FR-032 whole extension, named, by user  | `commands/frames_close_tests.rs` (extension-wide), `scripts/check-extensions-background.ts` (names kinds)   |
| FR-033 wait, end now or cancel          | `backend/gate_tests.rs`, `commands/running_work_tests.rs`, `scripts/check-extensions-running-change.ts`     |
| SC-002 end within a second of the clock | `backend/bounds_tests.rs`                                                                                   |
| SC-010 end at the close                 | `backend/close_tests.rs` (blocked call, no new call); shell, watch and job per kind: not automated, T080    |
| SC-011 bounded host call                | `backend/host_runner_tests.rs` (stalled worker, timeout within a second)                                    |
| SC-012, SC-013                          | the tests above; the two rig scenes (quickstart §4a, §4b) are on T057 and not run                           |
| SC-003 corpus of bypass attempts        | `backend/host_call_tests.rs`                                                                                |
| SC-004 next call after a failure        | `backend/isolation_tests.rs`                                                                                |
| SC-005 nothing kept between calls       | `backend/invoke_tests.rs`, `backend/fixtures_tests.rs`                                                      |
| SC-006 no difference without a block    | `registry/install_tests.rs`, `host_tests.rs`, `bridge/backend_call_tests.rs`                                |
| SC-007 changed component refused        | `backend/source_tests.rs`                                                                                   |
| SC-009 burst ends in results or errors  | `backend/scheduler_tests.rs` (burst of 40)                                                                  |

Without an automated test: **SC-001** (an author's first call, quickstart §1 to §3, done by hand with the
`backend-echo` example of the vault-sdk), **SC-008** (the same bundle on every platform: the compiler runs on
Android, research R11; the run inside the app is T056 and was not done), and the rig scene of T057.
