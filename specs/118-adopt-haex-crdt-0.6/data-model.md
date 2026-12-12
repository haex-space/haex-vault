# Data Model: Adopt haex-crdt 0.6

## Re-keyed tables (US1)

Each table gets a new first column, `id TEXT PRIMARY KEY NOT NULL`, and keeps every other column. The old key columns
stay `NOT NULL` and become `UNIQUE` together. Their foreign keys stay on the columns. The id is
`crdt_derived_id(<NS>, '<table>', <old key columns>)` (research R2).

| Table                         | Old primary key                             | New `UNIQUE`                                | Foreign keys kept                                   |
| ----------------------------- | ------------------------------------------- | ------------------------------------------- | --------------------------------------------------- |
| `preferences`                 | `(vault_device_uuid, key)`                  | `(vault_device_uuid, key)`                  | `vault_device_uuid → known_devices`                 |
| `vault_key_envelopes`         | `(key_id, recipient)` (BLOB)                | `(key_id, recipient)`                       | none                                                |
| `haex_passwords_pass_details` | `item_id` (PK + FK)                         | `item_id`                                   | `item_id → haex_passwords_item_details(id)` cascade |
| `haex_passwords_group_items`  | `item_id` (PK + FK)                         | `item_id`                                   | `item_id → item_details`, `group_id → groups`       |
| `haex_contacts_phone_runs`    | `vault_device_uuid` (PK + FK)               | `vault_device_uuid`                         | `vault_device_uuid → known_devices` cascade         |
| `extension_kv`                | `(vault_device_uuid, extension_id, key)`    | `(vault_device_uuid, extension_id, key)`    | `→ known_devices`, `→ extensions` cascade           |
| `model_checks`                | `(vault_device_uuid, model_id, check_name)` | `(vault_device_uuid, model_id, check_name)` | `→ known_devices` cascade                           |

The indexes of the old tables are created again (`idx_preferences_key`, `idx_pw_group_items_group`, the `parent_id`
index of pass details). Rows keep `haex_hlc_no_sync` and `haex_column_hlcs_no_sync`; the crate adds the HLC of a former
key column and signs every value on the first open (research R3).

## Provider state (Foundation, US3)

`DeviceSigner`, in memory, shared by the database configuration and the sync code:

- **own key**: the device's secp256k1 secret and x-only public key, set by the bootstrap hook (FR-015).
- **signers**: x-only public key → `Trusted` or `Removed { limit_hlc }`. Loaded from the effective device list and its
  removed devices, plus the own key; replaced, never edited, on every reload.

Transitions: empty → loaded (bootstrap, or the link `Trust` message) → reloaded (after `device_lists` changes) →
`retry_held`.

## Held groups and progress (US2)

Owned by the crate (`HeldGroup { origin, hlc, scope, reason, bytes }`, `ProgressVector`). haex-vault's view:

- **scope**: the extension prefix of the tables a group writes, or none for core tables.
- **policy reasons**: `awaiting_purge`, `dev_version`; `Refetch` for an outdated origin (research R8).
- **limit**: 256 MiB per scope; a refused group sets `extension_device_status.error = 'parked_limit'`.

Removed: `sync_parked_groups_no_sync` and `sync_progress_no_sync`, after the one-time import (research R7).
