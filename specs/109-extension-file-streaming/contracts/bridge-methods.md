# Contract: bridge methods for streams and write sessions (spec 109)

Six rows for the allowlist (`extensions/bridge/allowlist.rs`), level and permission as the file methods of spec 017
(`contracts/bridge.md`, kind `filesystem`). Parameters and answers are JSON as for every bridge method. Errors use the
codes of `ExtensionErrorCode`; a `1004` carries the same `details` as for `read_file`, and the SDK waits for the
person's answer and retries.

## `extension_filesystem_open_stream`

`{path}` → `{streamId, url, size, mimeType}`

`path` is a path or the name of a document the frame chose (spec 043 FR-022), as for `read_file`.

- Authorization: exactly `read_file`'s (`authorize`, at the real target, haex-vault's own places closed, a dialog
  choice of this frame, the `filesystem` permission, the question to the person), or the frame's own document.
- Then: the file is opened once; it must be a regular, seekable file; `size` is read from the open file.
- `url` is the stream address (see `stream-address.md`); `streamId` names the stream to `close_stream`.

| Failure                                                           | Code | Notes                    |
| ----------------------------------------------------------------- | ---- | ------------------------ |
| not allowed / protected                                           | 1002 | as `read_file`           |
| the person must answer                                            | 1004 | as `read_file`           |
| no free paths here (Android, iOS), not a document the frame chose | 8001 | as `read_file`           |
| not a file, not seekable, cannot be opened                        | 2001 | `Filesystem`             |
| 16 streams and write sessions already open                        | 7000 | `LimitExceeded` (FR-007) |
| missing or wrong `path`                                           | 3001 | `Validation`             |

## `extension_filesystem_close_stream`

`{streamId}` → `null`

Ends one stream of the calling frame: its address stops working and the file is closed. An id that is unknown or
belongs to another frame answers `1001` (`NotFound`) and reveals nothing about the other frame's streams. Ending a
stream that already ended is `1001` too, so an extension can ignore it.

## `extension_filesystem_write_open`

`{path}` → `{writeId, maxPieceBytes}`

- Authorization: as `write_file` at the real target (`Access::Write`). A document (a name the frame chose) is refused
  with `8000` (`NotSupported`): writing a big document in parts is not offered (spec assumptions).
- A uniquely named temporary file is created exclusively next to the target when the grant also covers that location,
  otherwise in the host's scratch folder (research R7). The target is not touched. The file belongs to this session;
  cleanup never opens or removes another session's file.
- `maxPieceBytes` is the most a piece may decode to (`max_response_bytes / 4 * 3`).
- Failures: as `open_stream`, with `7000` for the shared limit.

## `extension_filesystem_write_append`

`{writeId, offset, data}` → `{written}`

`data` is base64. `offset` must equal the bytes written so far, else `3001` and nothing is written. A piece that
decodes to more than `maxPieceBytes` is `7000`. `written` is the new total. A failed write to disk (full disk, gone
medium) is `2001` and the session stays open until the extension aborts it or its frame ends.

## `extension_filesystem_write_finish`

`{writeId}` → `{size}`

Flushes and syncs the temporary file, then atomically replaces the target with `rename` or the platform's equivalent.
If the temporary file is on another file system, finish copies it to a uniquely named staging file in the target's
directory, flushes and syncs that staging file, then atomically replaces the target with it. The target is never the
destination of a copy: it stays unchanged until the complete new content is ready for the final replacement. Staging files are created exclusively and
belong to that write session; the host creates and removes them as implementation details of the already-authorized
write to the target, without treating them as additional extension write targets. On failure, finish removes only
that session's temporary and staging files, leaves the target as it was, and returns `2001`. On success, the session
ends and its temporary file is removed.

## `extension_filesystem_write_abort`

`{writeId}` → `null`

Deletes the temporary file and ends the session; the target is as it was. Unknown, finished or foreign ids answer
`1001`.

## What ends a session or a stream without a call

The close of the frame and (for what a permission allowed) the revocation of that permission. A write session is
aborted by each of them and its temporary file is deleted; a stream is closed. The end of the vault session ends the
process (ADR 0003): every address is gone with it, a write session leaves its temporary file behind, and the target is
unchanged.

## Documentation to align when this lands

The method list in `specs/017-extension-host/contracts/bridge.md` gets the six names in its `filesystem` row; the SDK
(its own repository) adds `openStream`, `closeStream`, `openWrite`, `writeChunk`, `finishWrite` and `abortWrite` to
its filesystem functions (FR-014).
