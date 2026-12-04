# Research: Big files stream to extensions (spec 109)

Every finding below was read in the code of this repository at the fork point of this branch. Where a claim could not be
checked, it says so and the plan names the task that checks it.

## R1 - How the bytes reach the frame

**Decision**: Reading goes over the local media server of spec 044 (`files/media/server.rs`). The host opens the file,
registers it as a source and gives the frame an address on `127.0.0.1`; the frame reads it with `fetch` and a `Range`
header, or hands the address to a `<video>` or `<audio>` element.

**Rationale**:

- The server already speaks what is needed: `GET`, `HEAD`, one range, `416` with the real size, a body copied through a
  fixed buffer of 256 KiB (`CHUNK`), tokens that end with their owner and with the vault session (spec 044
  contracts/media-server.md). Nothing of that is rebuilt.
- Its answers already carry `Access-Control-Allow-Origin: *`, the range headers and `Access-Control-Allow-Private-Network`
  (`files/media/http.rs`). An extension frame is a sandboxed iframe without `allow-same-origin`
  (`src/components/extensions/ExtensionFrame.vue`), so its origin is opaque and every request to the server is a
  cross-origin one; `*` is what makes that work without credentials.
- A video element needs an `http(s)` address on WebKitGTK (the reason the server exists, spec 044 research R4). A
  bridge call per part cannot feed a video element.

**Alternatives considered**:

- _The extension protocol (`haex-ext`) serves the stream._ Rejected: a custom protocol answer is one buffered body, so a
  range of any size is held whole in memory, and WebKitGTK does not play media from custom schemes. It would also mean a
  second range implementation next to the server's.
- _Parts over the bridge only (`read_range(path, offset, len)` as base64)._ Rejected as the main path: 33 % larger,
  one JSON message per part, no help for video. It stays possible later for a caller that cannot use `fetch`; it is
  not needed for the spec's stories.

## R2 - What a stream holds: the open file, not its path

**Decision**: A stream holds a `std::fs::File` opened once, after authorization, and reads ranges with positional reads
(`read_at` on Unix and Android, `seek_read` on Windows) on a blocking thread, copied through the server's 256 KiB
buffer. The path returned by authorization is opened without following its final path component, and the opened file's
identity (device and inode on Unix; file identity on Windows) is checked against the authorized target before it is
served. The size is read from the open file once and stays the size of the stream.

**Rationale**:

- `LocalFileSource` (`files/streaming.rs`) opens the file by path on every range. Between the authorization and a
  later range, a link or a rename can point that path at another file, so the check at the real target (FR-001,
  FR-046 of spec 017) would no longer describe what is read. Binding the one open handle to the authorized target
  prevents both this later redirection and a link swap between authorization and open.
- It gives FR-015 for free: the size is the one read at opening, a read behind it answers with nothing, and a file
  deleted from its folder stays readable while the stream is open.
- Positional reads share no file offset, so several ranges of one stream (a player and a prefetch, an emulator reading
  two places) run side by side. A duplicated handle (`try_clone`) would share one offset and race.
- `Opener::open` (`files/picked.rs`) returns a `std::fs::File` for a path and for an Android `content://` document
  alike, so the same source serves both of the spec's origins.

**Alternatives considered**: Reopen by path for every range and compare identity each time. Rejected: it adds a
platform-specific check to every read, and a document may have no path.

**Open point**: Some document providers (a cloud app) hand out a pipe, not a seekable file. Opening checks that the
handle seeks and is a regular file with a size; otherwise it refuses with the filesystem error (2001). The spec's
document story is limited to providers that supply a regular, seekable file; whether common providers pass that check
is only known on a device, and stage C records the result.

## R3 - Whose a stream is, and when it ends

**Decision**: The media server groups its tokens by an owner string (its `tab` parameter, today a tab id). Extension
streams use the id of the frame (`FrameSession.frame`) as that owner. Ending a frame calls `release_tab(frame)`.

**Rationale**:

- One existing call ends every stream of a frame, with no change to the server's API. `extension_frame_close`
  (`extensions/commands/frames.rs`) already calls `FsState::frame_closed`, the place that forgets everything a frame
  chose; the streams join it.
- The token is a random UUIDv4 and a request without a known token is `404`, so another frame, another extension or a
  program that does not know it cannot read the stream (FR-004). The address also carries the extension's id (R4), so
  a frame of another extension that learned it could neither load it (its policy) nor use it (the server). Within the
  extension the token is the only key, as for the file browser's own addresses.
- The server and every token end with the vault session (ADR 0003): `MediaServer::start` takes the gate's token.
- A drive released by spec 064 calls `release_under(prefix)`; streams registered with `register_file(root)` end with
  it, so an unplugged or ejected drive ends the stream instead of leaving the drive busy.

**Revocation (FR-005)**: `end_revoked_watches` is called wherever a permission changes (`commands/permissions.rs`,
`sql/changes.rs`). It ends a watch once no permission allows its folder any more. Streams use the same function: one
that a permission allowed ends when `decision(..., Read)` no longer says allow; one that a dialog choice allowed ends with
its frame, like the choice. The function is extended, not copied.

## R4 - The frame's policy must let it reach its own streams and nothing else

**Decision**: The policy of an extension frame (`extensions/protocol/csp.rs`) gets one more source, the part
`http://127.0.0.1:<port>/<extension-id>/` of the media server, in `media-src` and `connect-src`. It is added when the
bundle's policy is built (`registry/start.rs`), from an origin the host learns once at start-up, next to its file
environment, and the id of the extension being started. A stream's address is `http://127.0.0.1:<port>/<extension-id>/<token>`;
the server serves a token only under the id of the extension that owns it (amended 2026-12-04 at the operator's
request, as the files of an extension are bound by their URL prefix).

**Rationale**:

- Today `connect-src` and `media-src` allow only the bundle's own prefix, so an address on the server is blocked; this
  is the finding that keeps the feature from working with no host change at all.
- The port is random but fixed for the life of the process (`MediaServer::start` runs once in `lib.rs`), and the policy
  of a bundle is built at start in the same process, so the origin plus the extension's id is known when it is built.
- The path part keeps a frame of another extension out even if it learned a token: the web view refuses the request
  by policy, and the server refuses it because the id does not match. CSP host sources with a path are supported by
  all four web views. The binding is per extension, not per frame: the policy belongs to the bundle, so frames of one
  extension share it.
- A wildcard (`http://127.0.0.1:*`) would let a frame call any service the person runs on the same machine. FR-009
  forbids it, and a path under the exact origin does not need it.

**Not covered**: A development frame (spec 017 US12) is a page of a development server with its own policy, set by that
server. Streams work there only if that policy allows the origin; the host does not change it. This is noted in the
quickstart.

## R5 - Frames, tokens and mixed content (a risk with a first task)

Spec 044 listed "playback with seeking on Windows (WebView2) and Android" as the open risk of the server; it was
probed for the host's own window, not for an extension frame. Two things differ for a frame: its origin is opaque
(sandbox without `allow-same-origin`) and its document comes from the `haex-ext` scheme, which WebView2 and Android map
to `http://haex-ext.localhost`. Whether `fetch` with `Range` and a video element reach `http://127.0.0.1:<port>` from
there on all four systems is **not verified**. The first task of the plan is a probe on each system (extending the
existing platform probe, `platform_probe.rs`, which is built with a feature and serves fixtures from the same
server). If a system refuses, the fallback is R1's second alternative for reading on that system, and the spec's
success criterion SC-002 is revisited for it.

### Probe results (2026-12-04, branch `feat/109-stream-origin`)

The probe step `extension-frame-stream` runs in a frame with `sandbox="allow-scripts allow-pointer-lock"`: a `fetch`
with `Range: bytes=1000-1999`, then a muted `<video>` that plays and seeks to 6 s, all against the media server. Two
frame variants were measured:

- **srcdoc**: the frame's page is the window's own `srcdoc`, so it inherits the window's content policy
  (`script-src 'self'`) and loads its script from `http://tauri.localhost`.
- **served page**: the probe's own loopback server serves the frame's page (inline script, no policy), and the window
  frames it with `src` (the probe build adds `http://127.0.0.1:*` to the window's `frame-src`). Like a `haex-ext` page,
  it has a document of its own and no policy of the window's.

| System (web view)                | srcdoc frame                                       | served-page frame                 |
| -------------------------------- | -------------------------------------------------- | --------------------------------- |
| Android 15 emulator (Chrome 124) | passes (range 1000-1999, play 1.24 s, seek 6.47 s) | passes (play 0.45 s, seek 6.48 s) |
| macOS (WebKit)                   | passes (play 0.32 s, seek 6.25 s)                  | passes (play 0.32 s, seek 6.14 s) |
| Linux (WebKitGTK, under Xvfb)    | passes (play 0.30 s, seek 6.04 s)                  | passes (play 0.30 s, seek 6.04 s) |
| Windows (WebView2, Edge 158)     | **no answer**: the frame's script never started    | passes (play 0.87 s, seek 6.95 s) |

What this shows, and what it does not:

- On Windows the srcdoc frame did not refuse the server: its script never ran (the window saw the frame load, no message
  from it, no request to the server), so that measurement says nothing about the server. Time-boxing each part and
  recognising the frame by a nonce did not change it. The likely cause is the policy the srcdoc frame inherits; it is
  not proven. The served page, which has no inherited policy, reaches the server on all systems measured.
- **Not yet measured: the real mapped `haex-ext` document** on any system. Its origin is a mapped host
  (`http://haex-ext.localhost` on Windows and Android), which the served page (`http://127.0.0.1:<port>`) only
  approximates. The end-to-end scenario T024 covers Linux and Android; no CI job runs an extension frame on Windows or
  macOS, so those two stay unverified for the real document until it is run by hand there or a probe serves an
  extension document through the `haex-ext` handler.
- Android's served-page measurement first failed to build (Maven Central answered HTTP 429, not a code fault) and passed
  on the rerun.

## R6 - The limit per frame (FR-007)

**Decision**: 16 open streams and write sessions per frame together (clarified 2026-12-04). The 17th is refused with
`LimitExceeded` (7000), like other limits of the bridge. Closing one, or the frame ending, makes room.

## R7 - Writing in parts (FR-010, FR-011)

**Decision**: Four bridge calls: open, append (a piece with its offset), finish, abort. Pieces travel as base64, each no
larger than the extension's answer limit allows (`max_response_bytes / 4 * 3` bytes, as `remote_storage.rs` does), so
the memory of host and frame stays bounded per call. Each session exclusively creates its own uniquely named
temporary file and retains the authorized target's parent-directory handle. `finish` creates target-side files and
replaces the target relative to that handle, so a later parent-path change cannot redirect the write. It flushes and
syncs the temp, then atomically replaces the target; across file systems it copies into an exclusively created staging
file in the target directory, syncs that complete file, and atomically replaces the target with it (using the platform's
replacement operation where plain `rename` does not replace an existing file). Replacement is the commit point: a
failure before it leaves the old target unchanged, while a cleanup failure after it leaves the new target in place and
is reported as `cleanupWarnings` rather than as a failed finish. `abort`, the end of the frame and a revoked permission
delete the session's temporary file. A vault lock ends the process (ADR 0003), so nothing deletes it then; a crash before
replacement leaves the old target intact, while a crash after replacement leaves the committed new target intact.

**Rationale**:

- An upload through the media server (`PUT`) would give a second, token-only write path on a loopback port. A write
  should stay on the bridge, where every call is attributed to a frame and authorized (FR-046 of spec 017). The base64
  cost is paid per piece, not per file.
- The offset in every piece lets the host reject a piece that arrives out of order or twice, so a lost message cannot
  corrupt the file silently.
- Moving a finished temporary file over the target is what keeps "the old file stays until finish" (FR-010).

**Where the temporary file lies**: each session creates its own file exclusively, using a random session id in the
recognizable `.<name>.haex-part-<session-id>` name. A collision, including a file left by an earlier crash, fails
creation; it is never opened or removed as if it belonged to this session. The file is next to the target when the
extension's grant covers that location (a folder permission does); otherwise, for an exact grant such as one from a
save dialog, it is in the host's scratch folder. At finish across file systems, the host exclusively creates a
session-specific staging file in the target's directory, copies and syncs the complete content there, renames it over
the target, then removes the session's scratch file. These host-managed staging files are part of the authorized write
to the chosen target; they do not let the extension address or write any other path. Cleanup removes only paths
exclusively created by that session.

**Limits that stay**: A crash leaves a temporary file behind. Next to the target there is no sweep (the unique name
keeps the `.<name>.haex-part-<session-id>` convention recognizable); in the scratch folder the existing
`prune_scratch` sweep applies. Documents (Android) are out: opening one for writing cuts it to zero (`Opener::open`
with `write`), so the old content cannot stay (spec assumption).

## R8 - Which file kinds stream

A stream is refused unless the open file is a regular file (a device or a pipe has no end, as `read_file` already
says). The media type comes from the file name (`extensions/mime.rs`), `application/octet-stream` for a document
without a name.

## R9 - Where the code goes (the size rule)

New code goes into new files, so that no file nears the 500 lines the constitution sets as the boundary:
`files/streaming_open.rs` (the source), `extensions/fs/streams.rs` and `extensions/fs/writes.rs` (state and handlers).
`bridge/allowlist.rs` is a flat table that says it exceeds 500 lines on purpose; six rows are added to it as the
file's own header allows. Tests go into separate files next to the module (`*_tests.rs`), as the repository does.

## R10 - What this does not touch

The file browser's own use of the server, the permission prompts, the SDK release (a change in its own repository that
follows the host), encrypted folders, remote storage and peers (spec Assumptions).
