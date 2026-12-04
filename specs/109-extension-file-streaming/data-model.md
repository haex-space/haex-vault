# Data Model: Big files stream to extensions (spec 109)

Everything here lives in memory of the running process (like the dialog choices and watches next to it in `FsState`);
nothing is stored in the vault and nothing syncs. All of it ends with the vault session.

## FileStream

A read-only handle on one open file, owned by one frame.

| Field          | Meaning                                                                                                                                     |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| `id`           | The token of its address; random UUIDv4. It is also the key of the stream in the frame's list.                                              |
| `url`          | The stream address (spec: Key Entities): `http://127.0.0.1:<port>/<id>`; what the frame is given.                                           |
| `extension_id` | The extension of the frame.                                                                                                                 |
| `frame`        | The frame that opened it; also the owner string the media server groups its tokens by.                                                      |
| `allowed_by`   | `Choice` (a dialog choice of this frame) or `Permission` (a stored or temporary grant).                                                     |
| `root`         | The real path, when the file lies at one (a document has none). Used to end the stream with a revoked permission and with a released drive. |
| `size`         | Bytes, read from the open file at opening; never changes (FR-015).                                                                          |
| `mime_type`    | From the file name; `application/octet-stream` without one.                                                                                 |

The open `std::fs::File` is held by the source the media server serves, not by this record; ending the token drops
the file.

**Rules**: at most 16 `FileStream`s and `WriteSession`s per frame together (FR-007); only a regular, seekable file
(FR-006); created only after the authorization of `read_file` (FR-001).

**Ends when**: the extension closes it; its frame closes; its permission is revoked (`allowed_by = Permission`); the
drive of its `root` is released; the vault session ends (the process ends, ADR 0003).

## WriteSession

A write of one file in parts.

| Field                                 | Meaning                                                                                                          |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `id`                                  | Random UUIDv4.                                                                                                   |
| `extension_id`, `frame`, `allowed_by` | As for `FileStream`.                                                                                             |
| `target`                              | The real path to be written.                                                                                     |
| `target_parent`                       | The retained handle to the authorized target's parent directory, used for target-side files and replacement.     |
| `temp`                                | This session's exclusively created, uniquely named temporary file (next to the target or in the scratch folder). |
| `written`                             | Bytes received so far; the next piece must start here.                                                           |

The open temporary file and retained parent-directory handle are held by the session record. If finish crosses file
systems, it also owns an exclusively created staging file in the target directory; cleanup removes only files created
by that session. Atomic replacement is the commit point: a pre-commit failure leaves the target unchanged, while a
post-commit cleanup failure leaves the new target in place and is reported as a cleanup warning.

**Rules**: only a path (FR-010, assumptions); the target is authorized as `write_file` at its real target; a piece's
`offset` must equal `written` and its decoded size must fit the answer limit (FR-011).

**State**: `open` → (`append`)\* → `finished` (the temporary file moved over the target) or `aborted` (deleted).
A session that is `open` when its frame closes or its permission is revoked becomes `aborted` (the temporary file is
deleted). When the process ends (the vault locks, a crash) the temporary file may stay. In every case the target is unchanged.

## Where they are kept

`FsState` (`extensions/fs/mod.rs`) gains `streams` and `writes`, next to `choices`, `documents` and `watches`. The
media server's own table (token → owner, root, source) is the other half of a `FileStream`; the record in `FsState`
exists to find a frame's streams for the limit, for `close`, and for revocation.
