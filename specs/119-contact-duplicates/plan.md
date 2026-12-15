# Implementation Plan: Merge duplicate contacts

**Spec**: [spec.md](spec.md) · **Builds on**: [051 plan](../051-phone-contacts/plan.md)

## Reuse

| Need                                                                  | Existing code                                               | Change                                                                                               |
| --------------------------------------------------------------------- | ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Name, number and address keys, `phones_match`, clear versus uncertain | `src-tauri/src/contacts/phone/merge.rs` (`keys`, `find`)    | Move to `contacts/duplicates/keys.rs` (neutral), re-export from `phone::merge`; its tests move along |
| Derived ids                                                           | `contacts/ids.rs` (`target_id`, `link_id`, `member_id`)     | Add `merged_value_id(winner, source_value)` and `redirect_id(loser)`                                 |
| Mass limit (more than 10 and more than 10 %)                          | 051 R9, `contacts/phone/guard.rs`                           | Reuse the threshold function with the stricter participating-phone denominator                       |
| Pair overview and decisions                                           | 051 FR-019 overview (`Pair`, `PairDecision`, `matching.rs`) | Reuse the pair view model; a second source (book against book)                                       |
| Background work after open                                            | `contacts/maintenance.rs` (tracked session work)            | Same spawn pattern for the after-sync pass                                                           |
| History entries                                                       | spec 117                                                    | One entry per pass                                                                                   |

## Design

### Where the code lives

`src-tauri/src/contacts/duplicates/`: `keys.rs` (moved), `groups.rs` (graph, clear versus uncertain, winner),
`merge.rs` (one transaction per group), `redirect.rs`, `kept_apart.rs`, `pass.rs` (trigger, limit, history).
Tests in `*_tests.rs` beside each. Commands in `contacts/commands/duplicates.rs`: `contacts_duplicates_list`,
`contacts_duplicates_merge(ids)`, `contacts_duplicates_keep_apart(pair)`.

### Grouping

1. Load every contact except the own contact: id, `created_at`, `origin_kind`, names, phone and
   e-mail values. Build keys.
2. Index by name key, number tail and address to avoid the quadratic comparison (115 contacts are trivial; address
   books reach thousands).
3. Edge = clear pair. A group is a connected component. It is **clear** if it is a clique of clear pairs, every
   member has exactly one clear candidate in the full address book, and it has no `card` contact; otherwise
   **uncertain** and its pairs go to the overview (051 R8).
4. Uncertain pairs (name only, reach only) are listed unless kept apart (FR-008).

### Merge of one group (one write transaction)

Winner by `created_at`, `id`. For each loser, in id order: values (id `merged_value_id`), scalar fill; preserve each
different nonempty loser scalar by appending a field-labeled entry with the loser id to the winner note, idempotently;
group
members (`member_id(group, winner)`), `UPDATE haex_contacts_phone_links SET contact_id = winner`, targets
(`target_id(winner, device)`), the other references of the inventory, the redirect row, then `DELETE` of the loser.
All inserts use `INSERT OR IGNORE` semantics through the CRDT layer's upsert, so a second device doing the same
work writes equal rows. Updating the link's `contact_id` is a column write on the same row id, so two devices
agree by last-writer-wins.

### Why this converges

Winner choice, copied row ids and the target ids depend only on the data, not on the device or the time. Two devices
that merge the same group write the same rows. A device that merges a group another device already merged finds the
losers gone and does nothing. A device that has merged A into B while another merged B into A cannot happen: the
winner is a function of the group, and the group is the same. When the group differs (a new member arrived on one
side), the later pass merges the rest into the same winner, because the oldest member does not change.

### Redirect

`haex_contacts_redirects` (synchronised): `id` = `redirect_id(loser)`, `loser_id`, `winner_id`, `created_at`. Reads
by id (agent tools, extension API, chat peers) follow one hop. T001 lists the readers.

### Kept apart

`haex_contacts_kept_apart` (synchronised): `id` = UUIDv5 of the sorted pair, `pair_hash` of the two contacts' keys at
decision time. The pair is offered again when the hash of either contact's keys changed.

### Trigger

`pass::schedule()` after a sync batch that touched `haex_contacts*` (the event the contacts page already uses,
spec 051 live-data subscription), debounced 5 s, skipped while `phone::state` reports an active run; plus the
command from the page. The pass computes groups, applies FR-007, merges clear groups below the limit, and stores the
rest as the overview's content (memory only; recomputed on open).

### Migration

One migration adds the two tables (`identity/migrations_contacts_duplicates.rs`), `HAEX_TRIGGER_VERSION` +1,
following the rules of `migrations_passwords.rs` (primary key, no UNIQUE, derived ids).

### UI

A "Merge duplicates" entry in the address book's header menu and a banner "N possible duplicates" when the overview
is not empty. The dialog lists groups and pairs with a per-group checkbox (default: clear groups checked, pairs
unchecked, FR-006) and one button. Texts through i18n; user-facing name "HaexVault".

## Order of the work

1. Tests for grouping and the merge transaction (T003 to T005), then the code.
2. Convergence test with two in-memory vaults (T008).
3. Phone-run test (T009).
4. Overview, commands, UI.
5. After-sync trigger and history entries.

## Risks

- A reference to a contact id in a table the inventory misses would be lost with the loser (cascade). T001 is the
  gate; T006 adds a test that fails when a table with a `contact_id` is not handled.
- Merging deletes the loser, which the phone sync turns into a raw-contact deletion if the link was not moved. FR-004
  orders the link move before the delete, and T009 proves the phone deletes nothing.
