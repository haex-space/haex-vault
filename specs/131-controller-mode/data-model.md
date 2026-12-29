# Data model: Controller mode, part 1

## Remembered folder (stored)

Table `extension_folder_choices_no_sync`, device-local.

| Column         | Type              | Rule                                 |
| -------------- | ----------------- | ------------------------------------ |
| `extension_id` | text, primary key | the asking extension                 |
| `path`         | text, not null    | the folder last taken on this device |

- Written when a folder is taken for reading and passed the protected-place check; saving files does not change it.
- Read when the extension names no start folder. If the folder no longer exists or is protected, the dialog starts at the
  overview.
- Grants nothing: every request is answered anew.
- Removed with the extension's local data; listed in spec 112's registry.

## Folder request (in memory)

| Field         | Meaning                                       |
| ------------- | --------------------------------------------- |
| `requestId`   | unguessable id                                |
| `frame`       | the asking frame; its end cancels the request |
| `extensionId` | for the name shown                            |
| `purpose`     | read this folder, or save N files into it     |
| `title`       | given by the extension, optional              |
| `startPath`   | resolved start folder, optional               |

One request per frame; several frames queue in the window. Ends by: a chosen path, cancel, the frame's end, vault close,
the wait limit of dialogs.

## Controller dialog (window, not stored)

| Field         | Meaning                                                                                |
| ------------- | -------------------------------------------------------------------------------------- |
| `root`        | the dialog's element                                                                   |
| `back`        | what B does at the top level (the non-granting answer)                                 |
| `open`, `key` | whether it is shown and visible, and which question it shows                           |
| `openedAt`    | for the half-second lock of A and B; set anew when `key` changes or it becomes visible |

State of the mode: `off` → `on` (first press, or a button held when a dialog appears) → `off` (trusted pointer, touch or
key input, controller disconnected). It lasts from one dialog to the next; the focus ring and the hint bar show only
while a dialog is open.
