# Data model: Message history

One new table that is not synced holds the kept toasts. The log lines (spec 098) and the extension log entries (spec 017
US5) are read where they are; nothing of them is stored again.

## Table `haex_message_history_no_sync` (not synced, encrypted with the vault)

| Column              | Type                 | Meaning                                                                    |
| ------------------- | -------------------- | -------------------------------------------------------------------------- |
| `id`                | TEXT PRIMARY KEY     | random entry id the recorder gives a toast at first sight (research R2)    |
| `vault_device_uuid` | TEXT NOT NULL        | the device that showed it; only this device's rows are listed              |
| `kind`              | TEXT NOT NULL        | `error`, `warning`, `success` or `info`                                    |
| `title`             | TEXT NOT NULL        | the title as shown, cut at 8 KiB like a 098 message (`MAX_TEXT`)           |
| `description`       | TEXT                 | the description as shown, same limit                                       |
| `origin`            | TEXT NOT NULL        | the app or extension of the focused tab, or the extension that raised it   |
| `first_at`          | INTEGER NOT NULL     | Unix milliseconds of the first showing                                     |
| `last_at`           | INTEGER NOT NULL     | Unix milliseconds of the last update or repeat; equals `first_at` at first |
| `repeats`           | INTEGER NOT NULL ≥ 1 | how often the same toast came within 10 s (research R2)                    |

Index on `(vault_device_uuid, last_at)`.

Validation: an unknown `kind` is refused by the command. Texts longer than the limit are cut with the 098 mark. `repeats`
and `last_at` only grow.

Bounds (FR-008): after each write and once at the unlock, in one transaction, rows of this device with `last_at` older
than 30 days and rows beyond the newest 500 of this device are deleted.

Registration: the table is listed in `src-tauri/src/local_data/registry.rs` as kind `message-history` (Vault, Clearable,
loss: "the kept toasts of this device"), which the migrated-vault test demands.

### Life of a kept toast

```text
 shown (not loading) ──► written (upsert by id)
 shown as loading ─────► not written ── turns into another type ──► written with that type
                                     └─ dismissed while loading ──► written as info
 same kind+title+description within 10 s of the last entry ──► repeats + 1, last_at = now
 updated by id (e.g. loading → error) ──► kind, title, description, last_at replaced
 older than 30 days / beyond 500 ──► deleted
 "Verlauf leeren" (spec 112) ──► all rows of the kind deleted
```

## History entry (not stored; built by `message_history_list`)

| Field     | Meaning                                                                                   |
| --------- | ----------------------------------------------------------------------------------------- |
| `source`  | `toast`, `log` (spec 098) or `extension` (spec 017 US5)                                   |
| `key`     | stable within one read: the toast id, the log line's file offset, the extension entry id  |
| `at`      | Unix milliseconds (for a toast its `last_at`; for a log line parsed per research R5)      |
| `firstAt` | toasts only                                                                               |
| `kind`    | `error`, `warning`, `success`, `info` (mapping in research R6)                            |
| `level`   | the original level text of a log or extension line (`ERROR`, `warn`, …); none for a toast |
| `origin`  | app or extension name, backend module path, `ui`, or the extension's name                 |
| `title`   | the toast title, or the first line of a log record                                        |
| `text`    | the toast description, or the remaining lines of the record (a stack)                     |
| `repeats` | toasts only                                                                               |

Order: `at` descending, then `source`, then `key`. The cursor of a page is the last entry's `(at, source, key)`.

## Ticket draft (not stored; built by `message_history_ticket`)

| Field          | Meaning                                                                                         |
| -------------- | ----------------------------------------------------------------------------------------------- |
| `title`        | `[<kind>] <first 80 characters of the entry's title>`, scrubbed                                 |
| `environment`  | app version, build kind, architecture, operating system and version, log level (research R11)   |
| `body`         | environment, the entry, and its neighbours (±10 s, at most 100) in a fenced block, scrubbed     |
| `link`         | the new-issue link; the short form when the full one would pass 7 000 characters (research R10) |
| `shortened`    | whether the link holds the short body and the full body is to be pasted                         |
| `securityLink` | the repository's private vulnerability report form, for a security finding (research R10)       |

Every text field has passed `report::scrub` (research R9) before it reaches the interface.
