# Data model: background runs

Both tables are local to the device (`_no_sync`), added by one migration with the next free number. No foreign key: a
development version has no row in `extensions`.

## `extension_background_no_sync`

| Column         | Type         | Rule        |
| -------------- | ------------ | ----------- |
| `extension_id` | text         | primary key |
| `enabled`      | integer, 0/1 | no row: 0   |

## `extension_background_runs_no_sync`

| Column         | Type          | Rule                                                 |
| -------------- | ------------- | ---------------------------------------------------- |
| `id`           | text          | primary key                                          |
| `extension_id` | text          | indexed                                              |
| `started_at`   | integer       | milliseconds                                         |
| `ended_at`     | integer, null | null: still running, or the app ended during the run |
| `outcome`      | text, null    | `ok` or the invocation error class                   |

At most 20 rows per extension; older ones are deleted when a run is written.

## State changes

- Install or update on this device with a manifest that declares `background`: `enabled` = 1, if the version before did not
  declare it. An existing row is kept otherwise.
- Sync brings such a version to another device: no row, so off.
- Development version: off until the user switches it on.
- Removal of the extension, on every device that learns of it, and unloading a development version: both tables' rows are
  deleted.
