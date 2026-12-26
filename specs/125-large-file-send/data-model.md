# Data model: Large files from the chat go as a file share

## `chat_attachments` (tracked, existing; migration `chat_attachment_share`)

| Column         | Type | Meaning                                                                           |
| -------------- | ---- | --------------------------------------------------------------------------------- |
| `share_id`     | TEXT | The file share's id at the sender's vault (UUID). Set only for `kind = 'share'`.  |
| `share_device` | TEXT | Endpoint id (64 hex) of the device that serves it. Set only for `kind = 'share'`. |

A row with `kind = 'share'` uses `name`, `mime` and `size` for display and leaves `sha256`, `blossom_url`,
`blob_sha256` and `blob_key` empty. `HAEX_TRIGGER_VERSION` rises by one.

**Validation on arrival**: decode each `fileShares` entry as raw JSON and parse it separately. `share_id` is a UUID,
`share_device` is 64 hex characters, `name` is at most 255 characters. A reference with a wrong JSON type or a failed
validation is left out; the message text and other valid references stay. The owner of the share is always the message's
`sender_vault` and is never read from the message (FR-007).

## `haex_files_interrupted_no_sync` (new, device-local; migration `files_interrupted`)

| Column              | Type    | Meaning                                                                       |
| ------------------- | ------- | ----------------------------------------------------------------------------- |
| `id`                | TEXT PK | The transfer's id                                                             |
| `vault_device_uuid` | TEXT    | The device that copies; a vault file copied elsewhere lists nothing there     |
| `source_id`         | TEXT    | Storage id: `peer:<device>` or `share:<id>`                                   |
| `target`            | TEXT    | The target folder on this device                                              |
| `items`             | TEXT    | JSON list: path at the source, relative name, size, folder or not             |
| `items_done`        | INTEGER | How many of `items` are finished                                              |
| `place`             | TEXT    | Final path of the current file, after an answered name conflict; may be empty |
| `part`              | TEXT    | Its part file; may be empty                                                   |
| `mark_etag`         | TEXT    | Version mark of the bytes in the part file; empty without a strong one        |
| `checkpoint`        | INTEGER | Bytes of the part file that are safely on the disk                            |
| `part_sha256`       | TEXT    | SHA-256 of these bytes, checked before the copy goes on                       |
| `finalizing_path`   | TEXT    | Destination path being atomically finalized; empty outside finalization       |
| `final_size`        | INTEGER | Expected size of the completed destination during finalization                |
| `final_sha256`      | TEXT    | SHA-256 of the completed part, persisted before its final rename              |
| `updated_at`        | INTEGER | Last change, Unix milliseconds; older than 30 days it goes (FR-016)           |

The table is `_no_sync`, so `HAEX_TRIGGER_VERSION` is not affected by it.

**Lifetime**: the row is written before the first byte, updated at every checkpoint and finished file, and removed when
the copy is done, cancelled or has failed for good. After the vault was closed it is what is left. Closing writes one
last checkpoint, so only the end of the app without a close costs up to 8 MiB.

**Finalization recovery**: after the part is complete and synced, persist `finalizing_path`, `final_size` and
`final_sha256` before the atomic rename. If the part is missing on resume but that destination matches both recorded
size and hash, the rename had completed and the item is marked done. A mismatching destination is a name conflict, not
this copy's completed output.

## States of a transfer in the window

```text
running ──break──▶ waiting ──device back──▶ running ──▶ done
   │                  │
   │                  ├──file changed / access gone──▶ failed
   │                  └──cancel──▶ (removed, part file gone)
   └──vault closed──▶ interrupted ──"Fortsetzen"──▶ running
                           └──"Verwerfen"──▶ (removed, part file gone)
```

`paused` stays as it is and may follow `running`.

## States of a share card

| Side      | State         | From                                                                  |
| --------- | ------------- | --------------------------------------------------------------------- |
| Sender    | shared, ended | Whether the conversation's vault has an access right to `share_id`    |
| Recipient | unknown       | Before the card is used: nothing is asked (FR-008)                    |
| Recipient | the answer    | `ready`, `unreachable`, `notShared`, `noContact` after using the card |
