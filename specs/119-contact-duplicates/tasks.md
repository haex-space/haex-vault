---
description: 'Task list for merging duplicate contacts (spec 119)'
---

# Tasks: Merge duplicate contacts

**Input**: [spec.md](spec.md), [plan.md](plan.md)

**Tests**: Included; every test task comes before the task that makes it pass.

## Notes for every task

- Start every search with graphify, grep only to follow up.
- Rust tests live in `*_tests.rs` beside the module.
- Build and test with `nix develop --command cargo …` inside `systemd-run --user --scope -p MemoryMax=20G`, `-j 4`,
  targeted tests only.
- No file over 500 lines.

## Phase 1: Inventory

- [x] T001 List every table and reader that holds a contact id (`contact_id` columns in `identity/migrations_contacts*.rs`,
      `chat/peer`, `extensions/peers`, agent tools, sharing 060, chat contact gate 099), and decide per item:
      re-point, redirect, or cascade is acceptable. Write the result to `research.md`.
- [x] T002 Move `contacts/phone/merge.rs` and its tests to `contacts/duplicates/keys.rs`, re-export from the old path.
      No behaviour change; existing tests pass.

## Phase 2: Grouping and merge (US1, US2)

- [x] T003 [US2] Tests for grouping: clear pair, name only, reach only, three-contact chain (uncertain), a three-way
      clique where every contact has multiple clear candidates (uncertain per 051 R8), own contact and card contacts
      excluded.
- [x] T004 [US1] Tests for the merge: union of values without a repeat, scalar fill, both occupied conflicting
      scalars preserved in the note exactly once across repeated passes, group members, links re-pointed, targets
      created, loser retired as a hidden redirect to the winner, nothing lost (FR-013).
- [x] T005 [US1] Implement `groups.rs` and `merge.rs`.
- [x] T006 Test that fails when a table with a contact reference is not handled by the merge (guard on T001).
- [x] T007 Dropped: moved rows keep their ids, so no new derived id is needed (plan, "Merge of one group").
- [x] T008 [US1] Convergence test: two in-memory vaults merge the same group before syncing; after sync one contact,
      no value twice (SC-002). A second case: a member arrives on one side only.
- [x] T009 [US1] Phone-run test: two links on one phone, merged, the next run deletes no raw contact (SC-003).

## Phase 3: Limit, kept apart (US2, US3)

- [x] T010 [US3] Tests for FR-007: 57 clear groups among 115 contacts merge nothing; 5 groups among 115 merge; a
      small phone-linked denominator blocks a pass that would exceed 10% of that phone's contacts even after its
      phone run has ended.
- [x] T011 Migration `0078_contacts_kept_apart`: a device-local table, so `HAEX_TRIGGER_VERSION` stays (FR-008).
- [x] T012 [US2] Tests and code for kept-apart pairs, including the offer after a key change (FR-008).

## Phase 4: Pass, commands, UI (US3, US4)

- [x] T013 The loser stays as a hidden redirect to the winner, which only the phone sync follows (spec FR-004(g), FR-009,
      research R1).
- [x] T014 Tests and code for the pass: skip while a phone run is active, log line (FR-010, FR-012). The debounce is the 5 s settle of `duplicates/trigger.rs`.
- [x] T015 [US4] Commands `contacts_duplicates_list`, `_merge`, `_keep_apart` with tests.
- [x] T016 [US4] Overview dialog and banner in the address book; i18n; component test.
- [x] T017 [US3] Test of the whole case: 57 clear groups, one confirmation, all merged, phone deletes nothing (SC-004).

## Phase 5: Polish

- [ ] T018 Manual check on a phone and a desktop with the contacts of the report of 2026-12-15 (quickstart in
      `research.md`).
- [x] T019 Update `specs/051-phone-contacts/spec.md` "Nicht im Umfang" and FR-019 with a pointer to this spec.
