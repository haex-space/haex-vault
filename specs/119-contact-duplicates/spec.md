# Feature Specification: Merge duplicate contacts in the address book

**Feature Branch**: `119-contact-duplicates`
**Created**: 2026-12-15
**Status**: Implemented (manual T018 open)
**Builds on**: [051 phone contacts](../051-phone-contacts/spec.md) (FR-019, research R8, R9)

## Why

Spec 051 merges a phone's contacts with the address book once, before that device's first run (FR-019). Nothing
merges two contacts that exist side by side afterwards. On 2026-12-15 a vault was linked to the same phone a second
time, under a new device identity, and the contact sync ran again: every contact existed twice (57 of 115), one
copy per device identity, although both came from the same Android address book.

The same happens without a phone. Two vaults of one person create the same contact on their own (same name, same
number); when they sync, the address book shows both. This feature merges such duplicates, after a sync and on demand,
with the rule 051 already uses for the first run.

## Decisions (proposed 2026-12-15, to be confirmed by the operator in this PR)

- Duplicates are found among **all contacts of the address book**, not only between a phone and the book.
- The comparison is the one of 051 R8, unchanged: same name **and** at least one same number or e-mail address is
  _clear_; a match on the name alone or on a number or address alone is _uncertain_.
- Clear groups merge **automatically**, up to the mass limit of FR-007; everything else waits for the person.
- The merge is **deterministic**: every device that runs it reaches the same result, so two devices merging at the
  same time do not undo each other.
- A merge never deletes data: what the loser holds and the winner lacks moves to the winner first.

## User Scenarios & Testing

### User Story 1 - Contacts created twice become one (Priority: P1)

Mara created "Anna Schmidt, +49 170 1234567" on her desktop vault and, independently, on her phone vault. After the
two sync, the address book shows one "Anna Schmidt" holding both devices' details.

**Independent Test**: two contacts with the same name and number from different origin devices, run the merge,
expect one contact with the union of values.

**Acceptance Scenarios**:

1. **Given** two contacts with the same name and one same number, **When** the pass runs, **Then** one contact
   remains, with every value of both (the same value once) and the older contact's identity.
2. **Given** the merge ran on two devices before they synced with each other, **When** they sync, **Then** both
   hold the same single contact, with no value twice and no contact lost.
3. **Given** a contact linked to a raw contact on a phone and a duplicate linked to another raw contact on the same
   phone, **When** they merge, **Then** the phone shows one contact backed by both raw contacts, and the phone's
   next run deletes nothing.
4. **Given** the loser had the phone as a sync target, **When** they merge, **Then** the winner has it as a target
   and the phone writes to the account of the winner's target.

### User Story 2 - Uncertain matches are decided by the person (Priority: P1)

Two contacts "Anna Schmidt" with different numbers may be two people. HaexVault shows them as a pair and merges
only on the person's decision.

**Acceptance Scenarios**:

1. **Given** two contacts with the same name and no same number or address, **When** the pass runs, **Then** it
   merges nothing and lists the pair under "Possible duplicates".
2. **Given** the person chose "keep apart" for a pair, **When** the pass runs again, **Then** the pair is not
   offered again (until one of the two contacts gains or loses a name, number or address).
3. **Given** a group of three where A matches B and A matches C but B does not match C, **Then** the group is
   uncertain and the person decides.

### User Story 3 - A large first merge is confirmed once (Priority: P2)

More than 10 groups and more than 10 % of the contacts would merge in one pass (the case that started this
feature). Nothing merges on its own; the overview lists the groups and the person confirms them together.

**Acceptance Scenarios**:

1. **Given** 57 clear groups among 115 contacts, **When** the pass runs, **Then** it merges nothing and asks.
2. **Given** the person confirms, **Then** all 57 merge in one run and the phone deletes nothing.

### User Story 4 - Merge on demand (Priority: P2)

The address book has "Merge duplicates". It shows the overview of FR-006 and merges the groups the person selects.

## Edge Cases

- The person's own contact (`haex_contacts_own_card`) never merges with anything.
- A contact received as a card from another vault (`origin_kind = card`) is never merged on its own;
  it can appear in a pair the person confirms.
- A contact that gains a link, a target or a value on another device while this device merges: the later write
  refers to the loser's id, which stays as a hidden redirect to the winner (FR-004(g), research R1); values that
  arrive on it are moved to the winner. The result converges; nothing is lost on the phone.
- Both contacts carry a different value in the same single-valued field (note, organization, job title): the
  winner's value stays and the loser's value is appended to the winner's note with its field name and source
  contact id. Repeated passes MUST NOT append it again.
- Contacts with several names (nickname, other order of given and family name) match by the key set of 051 R8.
- An agent or extension holds a contact id of the loser: it answers "no such contact" (FR-009), while the phone
  sync resolves its device-local stale mapping through the hidden merge redirect.
- The pass runs while the phone's contact run is active on this device: it waits and runs afterwards.

## Requirements

### Functional Requirements

- **FR-001**: HaexVault MUST find duplicates among all contacts of the address book with the keys of 051 R8 (names
  in both orders, normalised numbers with the end rule and the 7-digit minimum, lower-cased addresses).
- **FR-002**: A group is _clear_ when every pair in it is clear (same name and a same number or address) and every
  member has exactly one clear candidate in the full address book. More than one candidate makes the group
  _uncertain_, as in 051 R8. All other matches are _uncertain_. A clear match between contacts with different contact
  group memberships is not merged automatically but offered as a pair, so a background merge cannot widen the group
  scope of an extension or agent (amended during implementation, commit `4b29b419a`).
- **FR-003**: The winner of a group MUST be chosen by `created_at` ascending, then `id` ascending, so that every
  device chooses the same one.
- **FR-004**: Merging MUST, in one transaction: (a) copy every value of the losers that the winner lacks (same kind
  and same normalised value count as equal), (b) fill empty single-valued fields of the winner from the losers in
  winner-then-id order; when both have different nonempty values, keep the winner's field and append the loser's
  value to the winner's note with the field name and source contact id, idempotently, (c) move group memberships,
  (d) re-point every phone link (`haex_contacts_phone_links`),
  (e) create the targets of the losers for the winner, (f) re-point every other reference found by the inventory of
  T001, and only then (g) retire the losers as hidden redirects to the winner. The loser id stays resolvable for
  device-local phone mappings left behind while offline.
- **FR-005**: A merge MUST NOT create a row with a random id. Rows it moves (values, cards, phone links) keep their
  ids and change only their contact; rows it creates (targets, group memberships) use the derived ids of 051
  (`target_id`, `member_id`); the position of a moved value follows from the order of the data. So merges on two
  devices write the same rows, and per-column conflict resolution makes them one.
- **FR-006**: The "Possible duplicates" overview MUST list uncertain pairs and, when FR-007 holds a pass back, the
  clear groups, each with the names, numbers and addresses of its contacts and the winner, and MUST merge only what
  the person selects. The default for a pair is "keep apart".
- **FR-007**: An automatic pass MUST NOT merge when more than 10 groups and more than 10 % of the contacts in its
  safety denominator would merge in it. The denominator is the smaller of (a) all address-book contacts and (b)
  the number of contacts linked to each phone whose linked rows the pass would affect (use the smallest count for
  those phones); if no phone links are affected, use all address-book contacts. This applies 051 R9's stricter
  phone-linked denominator even though the duplicate pass waits until a phone run has ended. It then shows the groups
  for confirmation.
- **FR-008**: A pair the person kept apart MUST be remembered on this device until a name, number or address of one
  contact changes. The decision is device-local (`haex_contacts_kept_apart_no_sync`): a new synchronised table would
  raise the trigger version and stop devices of different versions from syncing, for a hint about what a screen asks.
- **FR-009**: A retired contact id answers like the id of any deleted contact to address-book and extension callers.
  The phone sync alone follows the hidden redirect, preserving device-local raw-contact mappings that were not
  available to the device that performed the merge.
- **FR-010**: The automatic pass MUST run after a sync has applied changes to contact tables, debounced, and never
  while a phone contact run is active on this device.
- **FR-011**: A merge MUST NOT write to the phone. The phone follows through the re-pointed links and hidden redirects, and the phone's
  run deletes a raw contact only when its link points to no contact (051 FR-016 safeguards stay).
- **FR-012**: Every merge MUST leave a line in the diagnostic log: how many contacts merged and by which rule
  (automatic or chosen). The line carries counts, never names or values. (An entry in the message history of
  spec 117 is for what the person was shown; the merge shows its result in the address book itself.)
- **FR-013**: Merging MUST NOT lose a value: after a merge, every value of every loser is on the winner, or the
  merge did not run.

### Key Entities

- **Duplicate group**: contacts that one person holds more than once; clear or uncertain.
- **Winner / loser**: the contact that stays, by FR-003, and the ones merged into it.
- **Kept-apart pair**: a decision of the person that two contacts are different.

## Success Criteria

- **SC-001**: A test with two vaults that create the same contact and sync ends with one contact on both, with the
  union of values (US1).
- **SC-002**: A test that runs the merge on both vaults before they exchange it ends with the same single contact
  and no value twice (US1, FR-005).
- **SC-003**: A phone-run test with two links on one phone, merged, deletes no raw contact (US1 scenario 3).
- **SC-004**: The 115-contact case (57 clear groups) merges nothing on its own and merges all 57 after one
  confirmation (US3).
- **SC-005**: No test finds a value missing after a merge (FR-013).

## Assumptions

- The first-run merge of 051 stays as it is; this feature adds the continuing one and reuses its comparison
  (`contacts/phone/merge.rs`), moved to a neutral module.
- A merge cannot be undone, as deleting a contact cannot. The history entry (FR-012) shows what merged.
- The new device identity per link (the cause of the 2026-12-15 duplicates) is not changed here.
