# Data Model: Readable Contact Names

## Contact

Existing entity stored in the synced vault contact tables.

| Field                            | Existing meaning                             | Feature behavior                                                                                            |
| -------------------------------- | -------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `given_name`                     | User-editable given name                     | Holds the generated given-name part only when no user-provided name exists; a user value takes precedence.  |
| `family_name`                    | User-editable family name                    | Holds the generated family-name part only when no user-provided name exists; a user value takes precedence. |
| `display_name`                   | Optional user-provided display name          | A non-empty user value is preserved and preferred for normal contact display.                               |
| `is_self` / fixed own-contact id | Identifies the current vault's own contact   | The special local label remains “Ich”; generated name parts are separate editable defaults.                 |
| stored vault card                | Associates a contact with a vault public key | Supplies the deterministic name seed; remains the identity used for share and authorization operations.     |

No new persisted columns or entities are required. Generated names use a fixed vocabulary and a deterministic mapping from the public key. When a contact is created or imported without a user-provided name, the pair is saved in `given_name` and `family_name`. Legacy records can receive the same pair in contact projections without overwriting existing user-entered values.

## File share grant

Existing grant identity remains `(contact_id, vault_pubkey)`. A stored `contact_name` is a historical snapshot; the UI resolves the current contact name first and uses the snapshot only as a fallback. The vault public key remains the identity key and is not replaced by the readable label.
