# Feature Specification: Big files stream to extensions

**Feature Branch**: `docs/109-extension-file-streaming`

**Created**: 2026-12-04

**Status**: Draft

**Input**: User description (operator, 2026-12-04): extensions that read big files (videos, ROM images) cannot do it
today, because the filesystem API hands a file over as one base64 string and so needs several times its size in
memory. Add a streaming read path for files an extension may already read (a path it has the permission for, or a
document the person picked), with the same authorization as `read_file`, handles that belong to one frame and end
with its tab or the vault lock, and consider writing big files the same way. The motivation is retro-game and
emulator extensions (a ROM library in a central folder of the person's disk), but the API is generic.

## Background

An extension reads a file with the filesystem API of the bridge (spec 017 US9, FR-046, FR-047): `read_file` returns the
whole content as one base64 string, `write_file` takes one. Three findings from reading the code shape this spec:

- **A big file cannot get through at all.** `read_file` refuses a file larger than the extension's
  `max_response_bytes`. Below that limit the file still exists in memory several times at once: as read, as base64
  (a third larger), inside the message to the frame, and decoded again in the frame. The limit protects the app; it
  also means a 700 MB video or a 100 MB ROM can never be read, however much the person allows.
- **The streaming part exists, but only for the host.** The local media server (spec 044 FR-012, FR-013) serves a
  file on `127.0.0.1` with byte ranges in chunks of 256 KiB, with one unguessable token per file and tab, and
  `files/streaming.rs` defines the `StreamingSource` it reads through. The file browser uses it. An extension cannot:
  the policy of an extension frame lets `connect-src` and `media-src` reach only the frame's own bundle prefix
  (`extensions/protocol/csp.rs`), so an address on the media server is blocked, and no bridge call hands one out.
- **A picked document is read the same way.** A document the person chose without a path (spec 043 FR-022) goes
  through the same `read_file` and the same limit.

Encrypted folders, remote storage and the web function of the bridge use the same pattern (a whole answer as base64
under the same limit). They are not part of this spec; see Assumptions.

## Clarifications

### Session 2026-12-04

- Q: Does writing big files belong in this spec? → A: Yes, as story 4 (P3), kept here; the plan may deliver it after
  the reading stories.
- Q: Which targets hold? → A: Those of SC-001, SC-002 and SC-005 as written (64 MiB memory growth, video start under
  2 s, jump under 1 s); they are revisited when the plan has a measurement.
- Q: Is a stream a snapshot of the file? → A: No. A read returns what the file holds at that moment; the size
  reported at opening does not change (FR-015).
- Q: How many streams may one frame have open? → A: 16 at once, write sessions included (FR-007).

### Session 2026-12-04 (planning findings, confirmed by the operator)

- FR-003 now limits bridge answers only: an address served over a local connection has no answer-size limit to
  enforce, and the host stays bounded by a fixed amount per request.
- FR-015: a stream holds the file, not its name, so a deleted file stays readable while the stream is open.
- FR-010 and the assumptions: writing in parts is for files at a path; a picked document cannot keep its old content
  until the end.

### Session 2026-12-04 (analysis findings, applied at the operator's request)

- FR-004: the address is a secret, not an identity; the binding to the frame holds for the bridge calls only.
- SC-004 and the assumptions: a vault lock ends the process (ADR 0003); a temporary file of an interrupted write may
  stay, the target never changes.
- FR-003, FR-010, FR-012 and the Key Entities were made exact; SC-001, SC-002 and SC-005 name how they are measured.

### Session 2026-12-04 (address bound to the extension, confirmed by the operator)

- Q: Should the address be bound to the frame or to the extension? → A: To the extension, as the files of an extension
  are (its URL prefix in its policy). The address becomes `http://127.0.0.1:<port>/<extension-id>/<token>`, the frame's
  policy names `http://127.0.0.1:<port>/<extension-id>/` instead of the whole origin, and the server serves a token only
  under its owner's id. A frame of another extension can neither load it nor use it. Binding it to one frame would need
  a policy per frame, which the policy per bundle does not give; frames of one extension stay one trust domain (FR-004,
  FR-009).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - An extension reads any part of a big file (Priority: P1)

A retro-game extension has been allowed to read the person's ROM folder. The person starts a game whose image is
200 MB. The extension asks for the file once, learns its size, and reads the parts it needs, in any order. The
app's memory use does not grow with the size of the file, and the same permission rules apply as for any other read.

**Why this priority**: This is the gap. Without it, big files stay out of reach of every extension, and everything
else here builds on the same handle.

**Independent Test**: Grant an extension read access to a folder with a 2 GiB file; read it completely in parts and
compare a checksum; watch the memory of the app while it runs.

**Acceptance Scenarios**:

1. **Given** an extension with the read permission for a folder, **When** it opens a 2 GiB file in it and reads it
   in parts, **Then** it receives exactly the bytes of the file, and the memory of the app stays within a fixed
   amount that does not depend on the file's size.
2. **Given** an extension without the permission, **When** it opens the file, **Then** the person is asked as for
   `read_file`, and a refusal opens nothing.
3. **Given** an open stream, **When** the extension reads the last 4 KiB first and then the first 4 KiB, **Then** both
   answers are correct (any order, no sequential-only reading).
4. **Given** a path that is a link to a file elsewhere, **When** the extension opens it, **Then** the permission is
   checked at the real target, as `read_file` does.

---

### User Story 2 - Video and audio play and seek from a file the extension may read (Priority: P2)

A media extension opens a 1 GB video the person allowed it to read and plays it in an ordinary video element,
jumping around in the film without waiting for the rest to load.

**Why this priority**: Videos are the other motivating case, and the browser's own player does the range requests,
so it needs an address, not a bridge call per part. It depends on the handle of story 1.

**Independent Test**: Open a large video through an extension, start it, jump to the middle and to the end, on each
desktop system and on Android.

**Acceptance Scenarios**:

1. **Given** an open stream of a video file, **When** the extension points a video element at it, **Then** the
   video plays and a jump to any position starts playing without reading the file up to there.
2. **Given** the same stream, **When** the extension tries to fetch any other address of the machine (another port,
   another host), **Then** that is still refused: the frame can reach its stream and nothing more.

---

### User Story 3 - A seekable picked document streams like a path (Priority: P2)

On a phone the person picks a video from the system's document picker; the extension receives a document without a
path (spec 043). If the provider supplies a regular, seekable file, the extension plays or reads it as a stream,
exactly as it would a file at a path. A provider that supplies a pipe or another non-seekable source is refused.

**Why this priority**: On Android most files are documents, not paths, so without this the feature would stay
desktop-only.

**Independent Test**: On Android, pick a large file in an extension and read parts of it; on desktop, the same with
a path.

**Acceptance Scenarios**:

1. **Given** a regular, seekable document the person picked for this frame, **When** the extension opens it as a
   stream, **Then** it reads any part of it under the same rule as `read_file` for that document (only the frame it
   was picked for).
2. **Given** a document picked for another frame or extension, **When** this extension opens it, **Then** it is
   refused as with `read_file`.
3. **Given** a picked document whose provider returns a pipe or another non-seekable source, **When** the extension
   opens it, **Then** it receives the existing unsupported-file error and no stream is left open.

---

### User Story 4 - An extension writes a big file in parts (Priority: P3)

An extension saves a recording or an exported disk image of several hundred MB to a place it may write. It sends the
data piece by piece and finishes. An interruption (tab closed, vault locked, disk full) never leaves a half-written
file where a complete one was.

**Why this priority**: Writing big files is rarer than reading them. It stays in this spec (clarification 2026-12-04)
because it shares the handle's lifecycle and authorization, but it is its own slice: the plan may deliver it after
stories 1 to 3.

**Independent Test**: Write 1 GiB in parts, compare a checksum; then abort in the middle over an existing file and
check that the old file is intact.

**Acceptance Scenarios**:

1. **Given** the write permission for a folder, **When** an extension writes a 1 GiB file in parts and finishes,
   **Then** the file has exactly that content and the memory of the app did not grow with its size.
2. **Given** an existing file, **When** a write over it is interrupted before it finishes, **Then** the old file is
   unchanged.
3. **Given** no write permission, **When** the extension starts a write, **Then** the person is asked as for
   `write_file`.

---

### Edge Cases

- A file that grows, shrinks or disappears while a stream is open (a download in the folder, an unplugged drive,
  spec 064): see FR-015. An unplugged drive ends in an error, not in a hang.
- A zero-byte file, a read starting at or past the end, a read longer than the rest of the file.
- A file larger than 4 GiB (positions exceed 32 bits).
- Many parts requested at the same time by one frame (an emulator reading a disk image in several places).
- The tab closes, the frame is reloaded, or the vault locks while a part is being read.
- The person withdraws the permission while a stream is open.
- An extension that opens streams and never ends them.
- A path that is not a regular file (device, pipe, folder): refused, as `read_file` does.
- A frame of another extension that has learned a stream's address: it cannot load it, because its policy names only its
  own extension's part of the server and the server serves the address only under the owner's id (FR-004, FR-009). A
  program on the machine, or another frame of the same extension, that has learned it: the address works for whoever
  holds it while the stream is open (FR-004); a bridge call that names another frame's stream finds nothing.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: An extension MUST be able to open a file for reading as a stream and learn its size. Opening is
  authorized exactly as `read_file` (a path under a permission with the person's confirmation, a regular, seekable
  document picked for that frame), with the same outcomes (granted, refused, ask), checked at the real target of a
  link. A picked document whose provider returns a non-seekable source is refused with the existing unsupported-file
  error.
- **FR-002**: A stream MUST allow reading any byte range, in any order, any number of times. The host MUST hold no
  more than a fixed small amount of the file in memory per request, whatever the size of the file.
- **FR-003**: The size of the whole file MUST NOT be limited by the extension's answer-size limit. A bridge answer
  (`read_file`) and a piece of a write sent over the bridge stay limited by it. A stream is bounded in the host by a fixed amount per
  request; how much of it the frame reads at once is the frame's own choice.
- **FR-004**: A stream MUST belong to the frame that opened it: it is opened, closed and counted for that frame, and a
  call that names another frame's stream finds nothing. It MUST end when that frame ends (tab closed, frame reloaded),
  when the extension ends it, and when the vault session ends. Its address is unguessable, known only to the frame it
  was given to, and bound to the extension: it carries the extension's id, the policy of a frame of another extension
  does not let that frame load it, and the server serves it under no other id. The address is a secret, not a frame's
  identity: the host cannot tell which frame of the extension sends a request, so a frame that passes the address on to
  another frame of the same extension, or to a program on the machine, passes the access on, for as long as the stream
  is open.
- **FR-005**: When the person withdraws the permission a stream was opened under, the streams opened under it MUST
  end, as an open watch of the filesystem API does.
- **FR-006**: Only regular files MUST be streamable; anything else is refused with the error `read_file` gives.
- **FR-007**: A frame MUST NOT have more than 16 streams open at once (clarification 2026-12-04); write sessions
  count toward the same limit. The host refuses the next with a clear error, and ending one makes room again.
- **FR-008**: A frame MUST be able to give an open stream to a video or audio element and seek in it, on every
  system HaexVault runs on (Linux, macOS, Windows, Android).
- **FR-009**: Making a stream reachable for such an element MUST NOT let the frame reach any other network
  destination. The frame's rules for what it may load stay as they are, except for the part of the media server that carries its own
  extension's id, where its own streams are.
- **FR-010**: An extension MUST be able to write a file at a path in parts: start (authorized as `write_file`), send
  pieces in order, finish. Until it finishes, the file that was in that place stays as it was; aborting, or an
  interruption of any kind, leaves it so.
- **FR-011**: Writing in parts MUST NOT hold more than a fixed small amount of the data in memory, and a piece MUST
  NOT be larger than the answer-size limit.
- **FR-012**: `read_file` and `write_file` stay for small files. When `read_file` refuses a file for its size, the
  error MUST say that the stream is the way for bigger files, and a refusal of `write_file` for size that the write
  session is, so an extension author finds it.
- **FR-013**: Every refusal, failure and end of a stream MUST reach the extension as an error with a code from the
  bridge's existing list, and MUST NOT leave an open file or an address that works behind.
- **FR-014**: The software development kit of extensions MUST offer these operations in the shape of its other
  filesystem functions. It is its own repository and follows the host, as for spec 108.
- **FR-015**: A stream is not a snapshot (clarification 2026-12-04). A read returns what the file holds at that
  moment. The size reported when the stream was opened stays the size of the stream: a read behind that end answers
  with nothing, however much the file has grown, and a file that has shrunk answers with the bytes that remain. A file
  whose medium is gone ends the read with an error and never hangs. A file deleted from its folder stays readable
  through the open stream where the system allows it, because the stream holds the file and not its name. The host
  neither copies the file nor locks it.

### Key Entities

- **File stream**: A read-only handle on one file, opened by one frame under one permission. Has a size, belongs to
  that frame, ends with it. Not a copy of the file.
- **Stream address**: What a video or audio element of the frame is given to read the stream, and the secret that
  finds the stream (`streamId` in the contract is its token). It works for whoever holds it and reaches it under the
  owning extension's id, as long as the stream is open (FR-004).
- **Write session**: A write to one file in parts, with its own handle; changes the target only when it finishes.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: An extension can read a 2 GiB file completely in parts, and the combined memory of the app and its web view
  processes during the read grows by less than 64 MiB over its idle level (measured as the quickstart says). Per-process
  memory is reported beside the combined figure to help locate growth.
- **SC-002**: A 1 GB video opened through an extension starts playing in under 2 seconds, and a jump to any point
  starts playing in under 1 second, on Linux, macOS, Windows and Android (measured as the quickstart says).
- **SC-003**: Every authorization case that `read_file` is tested for today (granted, refused, ask, picked document of
  another frame, link to a file elsewhere, folder or device as path) gives the same decision for a stream.
- **SC-004**: After the tab closes, every stream and address issued before is dead: 100 % of later reads and requests
  fail. Locking the vault ends the process (ADR 0003), so nothing survives it and there is nothing to check there.
- **SC-005**: An extension can write a 1 GiB file in parts, memory grows by less than 64 MiB (measured as the
  quickstart says), and an interrupted write over an existing file leaves that file byte for byte as it was.
- **SC-006**: A retro-game extension can load a ROM image of at least 100 MB from a folder the person granted, using
  only this API.

## Measurements

Initial measurements from the first run of `extension-file-streams-measure` on the Linux runner of CI (debug build of the
app, WebKitGTK under a virtual display), 2026-12-05. Other systems are not measured yet. That run stopped the jump timing
when the seek reached ready state; the scenario now measures through the first `playing` event after `seeked`, so its next
run supplies the comparable SC-002 measurement.

- **SC-001** (2 GiB read, checksum correct): Read in 8 MiB parts, all processes together grew by 124.5 MiB and by 136.9 MiB
  in the retry, over the 64 MiB limit: **not met as measured**. Read in 1 MiB parts, all processes grew by 41.6 MiB
  (app 0.1, network 2.9, web 40.2): met. The scenario reports app-process memory for both runs to help locate the growth.
- **SC-002** (1 GB video, a free box after the test film), run of 2026-12-05 (15:15 UTC) with the jump counted to the first
  `playing` after `seeked`: starts in 212 ms, limit 2 000 ms: met on this system. The jump to the middle takes 13 474 ms,
  limit 1 000 ms: **not met**. The events after the jump started come in one block: `seeking` 9 504 ms after the assignment
  to `currentTime`, then `canplay`, `playing` and `seeked` at 9 626 ms. A small range request that the frame itself sent at the
  same time also took 9 504 ms. So the web view did nothing for 9.5 s after the assignment, for the video and for the frame's
  own request alike; the data arrived 120 ms after that. Whether the host is slow to answer in those seconds or the web view's
  thread is blocked is not decided by this: the scenario now also sends a small range request every 300 ms from outside the web
  view, and its slowest answer says it.

Run of 2026-12-05 (18:00 UTC), same scenario with a request from outside the web view every 300 ms during the jump: the host
answered all 34 of them in at most 2 ms, while the web view again waited 9.5 s (`seeking` at 9 504 ms) and the frame's own
request again took 9 504 ms. So the host is not slow at the jump; the stall is in the web view (WebKitGTK on the CI runner,
under a virtual display). The next run adds a control, the same jump on the small film itself without the 1 GB file, to see
whether the stall depends on the file or is the web view's on this runner.

Open: whether the 9.5 s stall depends on the file (the 1 GB free box) or occurs for any video on this runner.

## Assumptions

- **Scope of sources**: Local files at a path, and documents the person picked (spec 043). Encrypted folders (spec
  048), remote storage (specs 029, 038, 050), peers and the web function have the same whole-answer limit and are
  left for later specs; a stream for them would reuse the same handle.
- **Reuse**: The local media server and `StreamingSource` of spec 044 are the natural base (chunked reads, ranges,
  tokens per tab, end with the vault lock). Whether a stream address is that server's or one of the extension
  protocol's is a design question for the plan; the requirements above hold either way. The frame's current policy
  forbids both until the plan changes it (FR-009).
- **No new permission kind**: A stream needs the permission `read_file` needs, a write session the one `write_file`
  needs. How a person grants a central folder for good (prompt wording, folder scope) is the existing flow of spec
  017 and is not changed here. Whether that flow already serves a ROM folder well is not verified and is a separate
  check.
- **Emulators still hold their image**: An emulator that loads a ROM into its own memory keeps it there; this spec
  removes the host side of the cost, not the extension's. Streaming a CD image through a lazily loaded virtual
  file system is the extension's design, not this spec's.
- **Writing in parts needs a path**: A picked document is opened for writing by cutting it to zero length, so "the
  file stays as it was until it finishes" cannot hold for it. Documents keep `write_file` for small files; writing a
  big document in parts is not part of this spec.
- **Android paths**: On Android only picked documents are assumed to work reliably; whether arbitrary absolute paths
  can be granted there is not verified and is not promised here.
- **Interruptions that end the process**: A write interrupted by something that ends the process (the vault locks,
  a crash) can leave its unfinished temporary file behind; the target is unchanged. Next to the target nothing sweeps
  such files; the name shows what they are.
- **Writing is ordered last, not optional**: Story 4 is in scope (clarification 2026-12-04). It depends on stories 1
  to 3 only for shared vocabulary, so the plan may deliver it later without changing them.
- **No backward compatibility**: HaexVault has no users yet; nothing is kept or aliased, only added.
- **Out of scope**: Changing the appearance of permission prompts, the file browser's use of the media server,
  and the SDK release itself (FR-014 names its shape only).
