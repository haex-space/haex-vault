# Research: Merge duplicate contacts

## R1 Every reference to a contact id (T001)

Done 2026-12-16 against `main` at the time of the inventory: the migrations (`identity/migrations_contacts*.rs`,
`migrations_chat_*.rs`, `migrations_file_shares.rs`) and every reader of a contact id outside `contacts/`.

**Foreign keys to `haex_contacts(id)`**, all `ON DELETE CASCADE` (found by `pragma_foreign_key_list`, and guarded by a
test in `duplicates/merge_tests.rs`, so a new one fails it):

| Table                         | What the merge does                                                                              |
| ----------------------------- | ------------------------------------------------------------------------------------------------ |
| `haex_contacts_values`        | values the winner lacks move (`contact_id`, position); equal ones go with the loser              |
| `haex_contacts_group_members` | memberships unite through `store::set_groups` (derived `member_id`)                              |
| `haex_contacts_cards`         | re-pointed (`contact_id`); the primary key is the card's hash                                    |
| `haex_contacts_targets`       | a target of the loser on a phone the winner has none for is created for the winner (`target_id`) |
| `haex_contacts_phone_links`   | re-pointed (`contact_id`); the row id comes from phone and raw contact                           |
| `haex_contacts_phone_issues`  | go with the loser; the next phone run raises a current one if it still applies                   |

**Not references:**

- The chat (`chat/peer`) identifies a peer by vault key and reads the contact through the card
  (`received::stored`), which the merge moves with `contact_id`.
- The gate decisions and blocked vaults (spec 099) are keyed by vault, not by contact.
- Extension permissions of kind `contacts` name groups, not contacts. A contact id reaches an extension only as an
  argument of a call (`extension_peers_invite`), which looks the contact up when it runs.
- `chat_attachments.contact` holds a shared card, not an id of the address book.
- The own contact has a fixed id and is never part of a merge.
- `haex_contacts_phone_known_no_sync` is device-local and deliberately has no foreign key. An offline phone can
  retain a raw-contact mapping to a loser after the merge; the kept row must carry a hidden redirect so that the
  next phone run resolves that mapping to the winner.
- Photos are referenced by hash from the contact row; the winner keeps its own and takes the loser's only when it has none.

**Result:** the six foreign keys are the whole foreign-key inventory. The device-local phone mapping is a separate
reference: a merge moves or recreates the foreign-key rows and retains the loser id as a hidden redirect to the winner.
