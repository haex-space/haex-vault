# Data model: Limits of an extension's backend per device

## Table `extension_backend_limits` (CRDT-synced, migration 0087)

| Column              | Type          | Rule                                                                                                          |
| ------------------- | ------------- | ------------------------------------------------------------------------------------------------------------- |
| `id`                | text          | primary key, `UUIDv5(NS_BLIM, extension_id ":" vault_device_uuid)`                                            |
| `extension_id`      | text          | FK `extensions(id)` ON DELETE CASCADE                                                                         |
| `vault_device_uuid` | text          | FK `known_devices(vault_device_uuid)` ON DELETE CASCADE; the nil UUID is the confirmed request                |
| `wall_clock_ms`     | integer, null | 1000 to 3600000; null: not set                                                                                |
| `memory_mib`        | integer, null | 16 and up for an own value, at most the ceiling of the device it is set on; a confirmed request may be higher |

haex-crdt opens a vault only when every synced table is keyed by one `NOT NULL` column that is no foreign key (spec 118),
so the key is derived from the pair, as for `extension_device_status`: every device gives a row the same `id`.
`HAEX_TRIGGER_VERSION` is raised by one (a new CRDT-tracked table).

Extension SQL cannot reach it: it is a core table (ADR-0008).

## Resolved values (not stored)

| Value    | Rule                                                                       |
| -------- | -------------------------------------------------------------------------- |
| run time | own value of this device, else confirmed request, else 60 s; 1 s to 1 h    |
| memory   | min(own value, else confirmed request, else 64 MiB; ceiling)               |
| fuel     | run time in seconds times 1e9                                              |
| ceiling  | `clamp(total memory / 8, 64 MiB, 4 GiB)`; 64 MiB when the total is unknown |

## State changes

- Install, first: the request is written as the confirmed request (a row with the nil device) when the manifest has one.
- Update with a request that does not raise: the confirmed request is replaced by the new one. With a request that raises: the
  same, after `confirmed`.
- Update whose manifest states no request (no `backend` block, or no `resources`): the confirmed request is deleted, so the
  default applies. No question, also when the default is above what was confirmed before.
- User sets or resets a value: the row of this device is inserted, changed or deleted.
- Removal: the rows are deleted, with data kept as well. Removing only marks the `extensions` row, so the cascade never
  fires; `registry/remove.rs` deletes them in its statement list, next to `extension_limits`.
