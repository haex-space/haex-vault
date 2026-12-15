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

- [ ] T001 List every table and reader that holds a contact id (`contact_id` columns in `identity/migrations_contacts*.rs`,
      `chat/peer`, `extensions/peers`, agent tools, sharing 060, chat contact gate 099), and decide per item:
      re-point, redirect, or cascade is acceptable. Write the result to `research.md`.
- [ ] T002 Move `contacts/phone/merge.rs` and its tests to `contacts/duplicates/keys.rs`, re-export from the old path.
      No behaviour change; existing tests pass.

## Phase 2: Grouping and merge (US1, US2)

- [ ] T003 [US2] Tests for grouping: clear pair, name only, reach only, three-contact chain (uncertain), a three-way
      clique where every contact has multiple clear candidates (uncertain per 051 R8), own contact and card contacts
      excluded.
- [ ] T004 [US1] Tests for the merge: union of values without a repeat, scalar fill, both occupied conflicting
      scalars preserved in the note exactly once across repeated passes, group members, links re-pointed, targets
      created, loser deleted, nothing lost (FR-013).
- [ ] T005 [US1] Implement `groups.rs` and `merge.rs`.
- [ ] T006 Test that fails when a table with a contact reference is not handled by the merge (guard on T001).
- [ ] T007 Add `merged_value_id` and `redirect_id` to `contacts/ids.rs` with tests (derived, stable, device independent).
- [ ] T008 [US1] Convergence test: two in-memory vaults merge the same group before syncing; after sync one contact,
      no value twice (SC-002). A second case: a member arrives on one side only.
- [ ] T009 [US1] Phone-run test: two links on one phone, merged, the next run deletes no raw contact (SC-003).

## Phase 3: Limit, kept apart, redirect (US2, US3)

- [ ] T010 [US3] Tests for FR-007: 57 clear groups among 115 contacts merge nothing; 5 groups among 115 merge; a
      small phone-linked denominator blocks a pass that would exceed 10% of that phone's contacts even after its
      phone run has ended.
- [ ] T011 Migration for `haex_contacts_redirects` and `haex_contacts_kept_apart`, `HAEX_TRIGGER_VERSION` +1.
- [ ] T012 [US2] Tests and code for kept-apart pairs, including the offer after a key change (FR-008).
- [ ] T013 Tests and code for the redirect on reads by agents, extensions and chat (FR-009).

## Phase 4: Pass, commands, UI (US3, US4)

- [ ] T014 Tests and code for the pass: debounce, skip while a phone run is active, history entry (FR-010, FR-012).
- [ ] T015 [US4] Commands `contacts_duplicates_list`, `_merge`, `_keep_apart` with tests.
- [ ] T016 [US4] Overview dialog and banner in the address book; i18n; component test.
- [ ] T017 [US3] Test of the whole case: 57 clear groups, one confirmation, all merged, phone deletes nothing (SC-004).

## Phase 5: Polish

- [ ] T018 Manual check on a phone and a desktop with the contacts of the report of 2026-12-15 (quickstart in
      `research.md`).
- [ ] T019 Update `specs/051-phone-contacts/spec.md` "Nicht im Umfang" and FR-019 with a pointer to this spec.
