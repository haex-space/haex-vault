# Contract: folder request between the host and its window

Extensions see no change: `extension_filesystem_select_folder({title?, defaultPath?}) → path | null` and
`extension_filesystem_save_files({title?, files}) → …`, which choose a folder the same way.

## Event `extension-folder-request` (host → window)

`{ requestId, frame, extensionId, purpose: { kind: 'read' } | { kind: 'save', count }, title: string | null,
startPath: string | null }`

## Command `extension_folder_resolve` (window → host)

`{ requestId, path: string | null }` — `null` is cancel. Unknown or ended ids are ignored. Not on the extension
allowlist. For a path the host resolves it and checks protected places as the asking method does (`touches_denied`: tree
reach for reading, path reach for saving). A protected folder is answered with an error **to the window** and the request
stays open. The method keeps its own check; the window's answer is not trusted beyond being the person's choice.

## Event `extension-folder-ended` (host → window)

`{ requestId, frame }` — sent on every end, also after an answer. The dialog closes. When it was the shown one and no other folder dialog is open, the window's part of that frame (`useExtensionFrame`) gives the keyboard back to its iframe.

## Errors

| Case                           | Extension receives                             |
| ------------------------------ | ---------------------------------------------- |
| cancel, frame end, wait limit  | `null`                                         |
| protected folder               | nothing; the person chooses another or cancels |
| asked again after two cancels  | `null`, no dialog                              |
| platform without folder choice | "not available", as today                      |

Two cancels of an extension within 10 seconds end its folder dialogs for 30 seconds, whichever frame asks; a chosen
folder forgets the cancel before it. The dialog covers the whole app, so an extension asking in a loop would otherwise
keep the person from closing it. Requests of its other frames that wait at that moment end with `null` too.

haex-vault's own folders and encrypted folders are not listed. Folders above its own data (home, `/`) are listed, so that one can pass through them; taking one for reading is refused. Saving checks path reach only, so a folder that merely contains a protected place can be taken.
