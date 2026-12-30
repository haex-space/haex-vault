# Data model: background runs

Both tables are added by one migration with the next free number and name the device they belong to (ADR 0001), so a
copied vault file switches nothing on. No foreign key to `extensions`: a development version has no row there.

## `extension_background_devices`

Synced like other device preferences; each device reads only its own row.

| Column              | Type         | Rule                                                |
| ------------------- | ------------ | --------------------------------------------------- |
| `extension_id`      | text         | primary key with `vault_device_uuid`                |
| `vault_device_uuid` | text         | foreign key to `known_devices`, `ON DELETE CASCADE` |
| `enabled`           | integer, 0/1 | no row: 0                                           |

## `extension_background_runs_no_sync`

| Column              | Type          | Rule                                                           |
| ------------------- | ------------- | -------------------------------------------------------------- |
| `id`                | text          | primary key                                                    |
| `extension_id`      | text          | indexed                                                        |
| `vault_device_uuid` | text          | the device that ran it; only its own rows are read and counted |
| `started_at`        | integer       | milliseconds                                                   |
| `ended_at`          | integer, null | null: still running, or the app ended during the run           |
| `outcome`           | text, null    | `ok` or the invocation error class                             |

At most 20 rows per extension; older ones are deleted when a run is written.

## State changes

- Install or update on this device with a manifest that declares `background`: `enabled` = 1, if the version before did not
  declare it. An existing row is kept otherwise.
- Sync brings such a version to another device: no row, so off.
- Development version: off until the user switches it on.
- A version without `background` (update, sync or development version): the row stays, but nothing runs, because a run
  needs the effective bundle to declare it.
- Removal of the extension, on every device that learns of it, and unloading a development version: the device deletes its
  own rows of both tables, never another device's. A device that purges late must not switch off a newer install elsewhere.
