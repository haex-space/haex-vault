# Tasks: Big files stream to extensions

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/bridge-methods.md](contracts/bridge-methods.md), [contracts/stream-address.md](contracts/stream-address.md),
[quickstart.md](quickstart.md)

**Where**: stages A to E and H are in this repository (haex-vault), stage F is in the SDK's own repository
(`haex-space/vault-sdk`). Paths are relative to the repository named by the stage.

**Tests**: required (the constitution asks for tests with a behavior change). Written first and seen to fail. Rust tests
live in `*_tests.rs` files next to the module, never inline; frontend and script checks are `node --test` files in
`scripts/`.

**Format**: `- [ ] T### [P?] [US?] description with file path`. `[P]` = a different file and no dependency on an open
task. Run every tool through `nix develop --command ...` from the checkout you work in; cargo through
`scripts/with-nix-host-bridge.sh`. Format every touched Markdown, JSON and TypeScript file with prettier from the
worktree's own directory before committing. Commits are Conventional Commits, English, short, with no tool attribution
lines. A pull request merges with rebase-merge or a merge commit, never squash. Each stage is its own topic branch in its own worktree. Keep new logic in `streams.rs` and `writes.rs`; `fs/mod.rs`
(391 lines today) only gets fields, module lines and one-line calls, and every stage checks that no touched file is
over 500 lines.

**Stories** (spec.md): US1 an extension reads any part of a big file (P1) · US2 video and audio play and seek (P2) · US3 a
picked document streams like a path (P2) · US4 an extension writes a big file in parts (P3).

## Pull requests (plan.md, "Delivery order")

| PR  | Tasks     | Delivers                                                                                |
| --- | --------- | --------------------------------------------------------------------------------------- |
| A   | T001-T013 | The frame-to-server probe, the server's origin, the frame's policy, the media handle    |
| B   | T014-T028 | Read streams for paths and their lifecycle (US1), playback and the frame's limits (US2) |
| C   | T029-T032 | Documents (US3)                                                                         |
| D   | T033-T038 | Write sessions (US4)                                                                    |
| F   | T039-T040 | The SDK functions, in `haex-space/vault-sdk`                                            |
| H   | T041-T043 | Contract row, close-out, results recorded in the spec                                   |

A is first and gates everything: if the probe fails on a system (T006), stop and revise the plan for it before B. T007
to T012 go into PR A only after T006 has passed. B needs
A. C and D each need B (they share `open_stream` and the limit) and are independent of each other. F needs only the
contract and can start after B is reviewed.

**State on 2026-12-24**: stages A and B are built and merged, and their code tasks are ticked. Left open in them: the
process tasks (T001, T002, T014, T023), the tab-close check of the scenario T024, the probe of the real `haex-ext` document (T004, T006, research R5), the
`write_file` half of T022 and the hand measurements (T025, T028). Stages C, D, the SDK and the close-out are not built.

---

## Phase 1: Setup (stage A)

- [ ] T001 Create a worktree for stage A from a fresh `origin/main`:
      `git worktree add .worktrees/109-stream-origin -b feat/109-stream-origin --no-track origin/main` (first check that
      `git log origin/main..HEAD` is empty in the checkout you start from). Work in it from now on.
- [ ] T002 Record the gates in the pull request description: the Rust test and clippy commands of the quickstart (also
      clippy for the Android target, because the code has platform branches), `pnpm check:platform-probe`, all other
      `pnpm check:*`, `pnpm typecheck`, `pnpm typecheck:scripts`, and `pnpm exec prettier --check .` from the worktree's
      directory.

---

## Phase 2: Foundational - the frame can reach a server, and the host can name it (stage A)

**Purpose**: nothing is built on the stream address until a frame is shown to reach it on every system (research R5);
the origin and the policy change alone change no behavior, because no stream exists yet.

**⚠️ CRITICAL**: no user story starts before T006 has passed on all four systems.

- [x] T003 [P] Write the failing check for a new probe step `extension-frame-stream` in `scripts/check-platform-probe.ts`
      and `scripts/lib/platformProbeResult.ts`: the result lists the step, and a report in which it failed makes the
      probe's verdict fail.
- [ ] T004 Add the step to the probe's window side in `src/lib/platformProbe.ts` and `src/lib/platformProbeMedia.ts`: it
      builds a sandboxed `srcdoc` iframe and loads a real mapped `haex-ext` fixture document using the same frame
      sandbox as `src/components/extensions/ExtensionFrame.vue`. From both frames, it does `fetch` with a `Range` header
      against a probe fixture served by the media server and plays and seeks the probe's video fixture in a `<video>`;
      it reports each result through the probe's IPC report. The `haex-ext` fixture must be a real extension document,
      not another `srcdoc` or a mocked protocol response.
- [x] T005 First read how `scripts/lib/platformProbeResult.ts` and `src-tauri/src/platform_probe.rs` name the existing
      steps that run only in the window (the fetch and media steps). If such a step needs a name in the Rust file, add a
      `pub const` next to `ENCRYPTED_VECTORS_STEP`; in every case add a line to the module's header comment saying what the
      new step asks. If nothing is needed in Rust, say so in the commit message.
- [ ] T006 Run the probe on Linux, macOS, Windows and Android (the `platform-probe` job and `scripts/ci/android-platform-probe.sh`).
      Record per system and per frame in `research.md` R5 whether `fetch` with `Range` and a seeking `<video>` reached the
      server from both the sandboxed `srcdoc` and the real mapped `haex-ext` document. **Gate**: if either frame refuses
      on one system, stop, write down the fallback for it (research R1, second alternative) and revise `plan.md` and the
      spec's SC-002 before T007 or any host implementation starts.
- [x] T007 [P] Write the failing test for `MediaServer::origin()` in `src-tauri/src/files/media/server_tests.rs`: it
      returns `http://127.0.0.1:<port>` with the server's port and no trailing slash.
- [x] T008 Add `MediaServer::origin()` in `src-tauri/src/files/media/server.rs` (next to `url_of`, which should call it).
- [x] T009 [P] Write the failing policy tests in `src-tauri/src/extensions/protocol/csp_tests.rs`: with a stream origin,
      `media-src` and `connect-src` list exactly that origin after the bundle prefix; without one the policy is
      byte-identical to today's; no other directive changes in either case; a wildcard port never appears (FR-009).
      Amended 2026-12-04: the source is `<origin>/<extension-id>/`, built by `registry/start.rs`; the policy takes it as
      a prefix ending in `/`.
- [x] T010 Give `policy` and `for_bundle` in `src-tauri/src/extensions/protocol/csp.rs` a `stream_origin: Option<&str>`
      and add it to `media-src` and `connect-src` only; update the callers in `src-tauri/src/extensions/registry/start.rs`
      (the `Started` construction near the policy) and the existing tests that call `policy`.
- [x] T011 Let the host learn the origin once: a field set once on `ExtensionHost` in
      `src-tauri/src/extensions/host.rs`, read by `registry/start.rs` when it builds a bundle's policy, and set from
      `src-tauri/src/lib.rs` right after `MediaServer::start` (which runs in setup before any frame starts).
- [x] T012 Give `FsState` the media server handle: `set_media(MediaServer)` and an accessor in
      `src-tauri/src/extensions/fs/mod.rs` (a cheap clone, as the server is), called from `src-tauri/src/lib.rs` next to
      the `set_environment` call, so the stream code of stage B reaches it from a `CallContext`.
- [x] T013 Run the tests of stage A (`cargo test --lib extensions::protocol::csp`, `files::media`), format, commit in
      small Conventional Commits, open PR A.

**Checkpoint**: a frame provably reaches the server on all four systems; the policy carries the origin; nothing else
changed.

---

## Phase 3: User Story 1 - An extension reads any part of a big file (Priority: P1) 🎯 MVP (stage B)

**Goal**: an extension opens a file it may read, learns its size, and reads any range in any order through an address,
with memory that does not grow with the file's size; the stream ends with its frame, a revoked permission and a released
drive.

**Independent Test**: grant an extension a folder with a 2 GiB file; read it completely in parts and compare a checksum
while watching the app's memory (quickstart step 3, SC-001).

### Setup for stage B

- [ ] T014 Create a worktree for stage B from a fresh `origin/main` once PR A is merged:
      `git worktree add .worktrees/109-read-streams -b feat/109-read-streams --no-track origin/main`.

### Tests for User Story 1 (write first, see them fail)

- [x] T015 [P] [US1] Write `src-tauri/src/files/streaming_open_tests.rs` for the open-file source: the size is the one
      read at opening and stays when the file grows or shrinks (FR-015); a range behind it is empty, a range past it is
      cut; ranges at the end then at the start return the right bytes; two ranges read side by side do not disturb each
      other; a file deleted from its folder stays readable (Unix); a link swapped for another file after opening does not
      change what is read (Unix); a zero-byte file reads as empty; a sparse file over 4 GiB (made with `set_len`; skipped where the file system cannot
      hold one) is read correctly at a position past 2^32; a folder, a pipe or a file that cannot seek is refused at
      construction.
- [x] T016 [P] [US1] Write `src-tauri/src/extensions/fs/streams_tests.rs` using `fs/test_support.rs`: every decision
      `fs_tests.rs` checks for `read_file` gives the same one for `open_stream` (granted folder, `1004` ask, `1002`
      refused, a dialog choice of this frame only, a link checked at its real target, haex-vault's own places closed, a
      folder or device refused) [SC-003]; the answer holds `streamId`, `url`, `size`, `mimeType`; reading the last 4 KiB
      then the first 4 KiB through the address gives both correctly [US1.3]; the 17th open stream is refused with `7000`
      and closing one makes room (FR-007); swapping a symlink after authorization but before open never serves the
      unauthorized target; `close_stream` of another frame's id is `1001`; closing the frame, revoking the
      permission and releasing the drive of the file (`release_under`) each make the address answer `404` and free its
      frame's stream slot, while a stream a dialog choice allowed is not ended by revoking an unrelated permission
      [SC-004]; closing the frame while a range is being served ends that request, and later requests answer `404`; a
      failed open (the limit reached, a file that cannot be opened) leaves no open file and no working address behind
      (FR-013); the address is `<origin>/<extension-id>/<token>`, and under another extension's id or without one it
      answers `404` (also in `src-tauri/src/files/media/server_tests.rs` for a scoped grant) [FR-004].

### Implementation for User Story 1

- [x] T017 [US1] Implement `OpenFileSource` in a new `src-tauri/src/files/streaming_open.rs` (declare it in
      `src-tauri/src/files/mod.rs`): it takes an open `std::fs::File`, checks regular and seekable, reads the size once,
      implements `StreamingSource`, and reads ranges with positional reads (`read_at` on Unix and Android, `seek_read` on
      Windows) on a blocking thread, wrapped as an `AsyncRead` with `tokio_util::io::StreamReader`, through the server's
      256 KiB buffer. No new dependency. Add a `ponytail:` comment where a positional read is copied per chunk.
- [x] T018 [US1] Add the record store in a new `src-tauri/src/extensions/fs/streams.rs`: `FileStreams` keyed by the
      stream's token, with `id`, `frame`, `extension_id`, `allowed_by`, `root` (data-model.md), a per-frame count that
      later also counts write sessions (one helper both stages call), and `end_frame`, `end_all` and `end_unless` in the
      shape of `Watches` in `extensions/fs/watch.rs`.
- [x] T019 [US1] Implement `open_stream` and `close_stream` in `src-tauri/src/extensions/fs/streams.rs` per
      `contracts/bridge-methods.md`: `authorize_by(ctx, path, Access::Read, Reach::Path)`, open without following the
      final path component, and verify the opened file's identity (device and inode on Unix; file identity on Windows)
      against the authorized target before serving it. Refuse a link swap between authorization and open. Refuse the
      17th with `LimitExceeded` before anything is opened, build the `OpenFileSource`, take the media type from
      `extensions::mime::for_path`, register it with `MediaServer::register_file(frame, root, source)` under the extension's id as scope (the server serves such a token only
      at `/<extension-id>/<token>`: `Grant` gets an optional scope, `http::token_of` reads it, grants of the host's own
      window have none and keep `/<token>`; address and tests change accordingly, amended 2026-12-04) and record it
      last, so that a failure on the way leaves neither an open file nor a registered address. The stream id is
      the address's token. Declare the module and its test module (`#[path = "streams_tests.rs"]`) in
      `src-tauri/src/extensions/fs/mod.rs`.
- [x] T020 [US1] Hook the lifecycle into `src-tauri/src/extensions/fs/mod.rs`: `FsState` gets `streams`; `frame_closed`
      calls `release_tab(frame)` on the media server and drops the frame's records (and `end_all` when it was the
      extension's last frame); the drive release path also drops records for files under the released drive when
      `release_under` ends their addresses, immediately freeing those frame slots; `end_revoked_watches` also ends the
      streams a permission allowed once `decision(..., Access::Read)` no longer says allow. Extend the function, do not
      copy it.
- [x] T021 [US1] Add the two rows `extension_filesystem_open_stream` and `extension_filesystem_close_stream` to
      `src-tauri/src/extensions/bridge/allowlist.rs` with `fs::streams::MODULE`; run the allowlist and dispatch tests
      (`extensions::bridge`) and fix any test that lists every method.
- [ ] T022 [US1] Change the "file too large" error of `read_file` in `src-tauri/src/extensions/fs/ops.rs` so its message
      says that `open_stream` is the way for bigger files (FR-012); extend the existing test in
      `src-tauri/src/extensions/fs/fs_tests.rs` that checks the refusal. Then read what `write_file` does with data over
      the limit (in `ops.rs` and in the dispatcher's message limit in `src-tauri/src/extensions/bridge/dispatch.rs`): if it
      refuses with a message of its own, make that message name the write session (a test next to the read one); if the
      refusal comes from the dispatcher before the handler runs, note that in the commit message and in `spec.md` FR-012.
- [ ] T023 [US1] Run `cargo test --lib extensions::fs`, `files::streaming_open`, `extensions::bridge` and clippy (also for the
      Android target); fix findings.

### End to end and by hand for User Story 1

- [ ] T024 [US1] Write the scenario `scripts/e2e/scenarios/extension-file-streams.test.ts` with a fixture extension, in
      the way `extension-dialog.test.ts` builds its fixture: the extension opens a stream on a file of known content, reads
      a range with `fetch` and checks the bytes, closes the stream, and a second open stream answers `404` after its tab
      closes. The fixture also reloads its frame and checks that the old address answers `404`, and loads a 100 MB file in
      parts into one buffer and checks its hash, as an emulator extension would [SC-006]. T006 already gates host
      implementation on the real mapped `haex-ext` frame; this scenario verifies stream behavior in a running app.
- [ ] T025 [US1] By hand (quickstart step 3): a 2 GiB file with a known checksum read completely in parts; the memory of
      the app grows by less than 64 MiB over idle, measured as the quickstart describes [SC-001]. Note the result under "Results" in `spec.md` (create the section on first use).

**Checkpoint**: US1 works for files at a path on the three desktop systems; the PR can open here as the MVP.

---

## Phase 4: User Story 2 - Video and audio play and seek (Priority: P2) (stage B)

**Goal**: a frame gives the address to a video or audio element and seeks; the frame still reaches no other address.

**Independent Test**: open a large video through an extension, start it, jump to the middle and to the end on each system
(quickstart step 3, SC-002).

- [x] T026 [P] [US2] Write the failing tests: in `src-tauri/src/extensions/fs/streams_tests.rs` the `mimeType` is
      `video/mp4` for `.mp4` and `application/octet-stream` for a name without an ending; in
      `src-tauri/src/files/media/server_tests.rs` a stream built from an `OpenFileSource` answers `HEAD` with the size,
      `GET` with `Range` with `206` and the right `Content-Range`, and a range behind the size with `416` and the size.
- [x] T027 [US2] Extend `scripts/e2e/scenarios/extension-file-streams.test.ts`: the fixture extension gives a small video
      file's address to a `<video>`, waits for it to play, seeks, and checks `currentTime`; and a `fetch` from the frame to
      a second local listener the scenario starts (another port on `127.0.0.1`) is refused by the policy [US2.2, FR-009]; and a fetch from the frame to the same token under a second extension's
      id is refused by the policy too [FR-004].
- [ ] T028 [US2] By hand (quickstart step 3): a 1 GB video through an extension starts in under 2 s and a jump to the
      middle starts in under 1 s on Linux, macOS, Windows, measured as the quickstart describes [SC-002]; the Android check follows with stage C. Note the result in
      `spec.md`; if a system misses the target, say so there and in `plan.md` before merging.

**Checkpoint**: US1 and US2 both work on the three desktop systems; PR B is complete. Android playback is checked with
stage C (T032).

---

## Phase 5: User Story 3 - A seekable picked document streams like a path (Priority: P2) (stage C)

**Goal**: a regular, seekable document the person picked without a path (Android) streams under the same rule as
`read_file` for it; a provider that returns a pipe or another non-seekable source is refused.

**Independent Test**: on Android pick a large file in an extension and read parts of it; on desktop the same with a path
(quickstart step 3, SC-002 on Android).

- [ ] T029 Create a worktree for stage C from a fresh `origin/main` once PR B is merged:
      `git worktree add .worktrees/109-stream-documents -b feat/109-stream-documents --no-track origin/main`.
- [ ] T030 [P] [US3] Write the failing tests in `src-tauri/src/extensions/fs/streams_tests.rs` with the `PathOpener` and
      `picked` helpers of `src-tauri/src/files/test_support.rs`: a document the frame chose streams and a range of it
      reads correctly; a document chosen for another frame or extension is refused as `read_file` refuses it; a document
      whose file does not seek (a pipe, Unix only) is refused with `2001`; the stream of a document has no `root` and ends
      with its frame.
- [ ] T031 [US3] Add the document branch to `open_stream` in `src-tauri/src/extensions/fs/streams.rs`: when
      `ctx.host.fs.document(frame, raw, Access::Read)` names one, open it through the environment's `opener` the way
      `files::picked::read` does, and build the same `OpenFileSource`; register without a `root`.
- [ ] T032 [US3] On an Android device (the emulator procedure of the end-to-end suite or a phone): pick a large video from
      local storage and from at least one cloud document provider, open it as a stream, seek in it, and note in `research.md`
      R2 which providers hand out a seekable file and which are refused; note the Android result of SC-002 in `spec.md`.

**Checkpoint**: US3 works; PR C is complete.

---

## Phase 6: User Story 4 - An extension writes a big file in parts (Priority: P3) (stage D)

**Goal**: an extension writes a big file piece by piece; the target changes only when it finishes; an interruption leaves
the old file untouched.

**Independent Test**: write 1 GiB in parts and compare a checksum; then abort a write over an existing file halfway and
check the old file (quickstart step 3, SC-005).

- [ ] T033 Create a worktree for stage D from a fresh `origin/main` once PR B is merged:
      `git worktree add .worktrees/109-write-sessions -b feat/109-write-sessions --no-track origin/main`.
- [ ] T034 [P] [US4] Write the failing tests in a new `src-tauri/src/extensions/fs/writes_tests.rs`: pieces in order
      produce exactly the written bytes after `write_finish`; a wrong `offset` is `3001` and writes nothing; a piece over
      `maxPieceBytes` is `7000`; before `write_finish` the target is byte for byte as it was; `write_abort`, a closed frame,
      a revoked permission each leave the old file unchanged and remove the temporary file (a vault lock ends the process and
      cannot be tested in-process; the target is unchanged there by construction); a
      target a folder grant covers gets a uniquely named, exclusively created temporary file next to it; two sessions
      targeting the same file have different temporary paths; a target only an exact dialog choice covers gets its file in
      the scratch folder and still finishes correctly, including a cross-filesystem finish through an exclusive staging
      file; an interrupted staging copy leaves the old target unchanged and cleans up only that session's files; a cleanup
      failure before replacement returns `2001`, leaves the target unchanged and reports the leftover in
      `cleanupWarnings`; a cleanup failure after replacement returns success with the new target and
      `temporary_file_cleanup_failed`; replacing the target's parent symlink after `write_open` never redirects the write
      outside the authorized directory in same- or cross-filesystem finish, including an exact-path grant using scratch;
      the test verifies the redirected destination stays unchanged; a name the frame chose as a document is refused with
      `8000`;
      the limit of 16 is shared with streams (a mix of both reaches it); unknown or foreign ids are `1001`.
- [ ] T035 [US4] Implement `WriteSessions` and the four handlers in a new `src-tauri/src/extensions/fs/writes.rs` per
      `contracts/bridge-methods.md`: `authorize_by(..., Access::Write, ...)` on the target and retain its parent-directory
      handle in the session; create all target-side temporary and staging files and perform both same- and cross-filesystem
      replacement relative to that handle; exclusively create a unique, session-specific temporary file in the chosen place
      (next to the target when `authorize` allows that location,
      otherwise `FsEnvironment::scratch`, research R7); `write_append` checks `offset` against `written` and the piece
      size, then writes; `write_finish` flushes and calls `sync_all`, then atomically replaces the target on the same file
      system or copies to an exclusively created staging file in the target directory, flushes and syncs it, and atomically
      replaces the target with that complete file across file systems. Use the platform's atomic replacement operation
      where plain `rename` does not replace an existing target. Replacement is the commit point: pre-commit failures
      return `2001` with the target unchanged, and post-commit cleanup failures return success with
      `cleanupWarnings`; in both cases report only this session's leftover files;
      `write_abort` and `Drop` remove the temporary file. Use the shared per-frame count of T018. Add a `ponytail:` comment
      that a crash or a vault lock leaves a temporary file next to the target and no sweep exists.
- [ ] T036 [US4] Hook the sessions into `src-tauri/src/extensions/fs/mod.rs`: `FsState` gets `writes`; `frame_closed` and
      `end_all` abort the frame's sessions; `end_revoked_watches` aborts the sessions a permission allowed once
      `decision(..., Access::Write)` no longer says allow.
- [ ] T037 [US4] Add the four rows (`extension_filesystem_write_open`, `_write_append`, `_write_finish`, `_write_abort`) to
      `src-tauri/src/extensions/bridge/allowlist.rs`; run the allowlist and dispatch tests.
- [ ] T038 [US4] By hand (quickstart step 3): write 1 GiB in parts and compare the checksum, the app's memory growing by less
      than 64 MiB; then abort a second write over the same file halfway and compare again [SC-005]. Extend the scenario
      `scripts/e2e/scenarios/extension-file-streams.test.ts` with a small write that finishes and one that aborts. Note the
      result in `spec.md`.

**Checkpoint**: US4 works; PR D is complete.

---

## Phase 7: The SDK (stage F, `haex-space/vault-sdk`)

- [ ] T039 In the SDK repository, in its own worktree and branch, add `openStream`, `closeStream`, `openWrite`,
      `writeChunk`, `finishWrite` and `abortWrite` to its filesystem functions in the shape of the existing ones, with their
      types and tests, following `contracts/bridge-methods.md` pinned as
      `haex-space/haex-vault@<full commit SHA>:specs/109-extension-file-streaming/contracts/bridge-methods.md` (the SHA of the
      merged stage B or D commit, never a branch).
- [ ] T040 In the SDK, document the functions in its README next to the other filesystem functions, including that a
      stream address is for the frame's own `fetch` and media elements only, and that big writes go through `writeChunk`.

---

## Phase 8: Polish and close-out (stage H)

- [ ] T041 [P] Add the six method names to the `filesystem` row of `specs/017-extension-host/contracts/bridge.md`, with one
      clause each (what the call does, that a stream is authorized as `read_file` and a write session as `write_file`).
- [ ] T042 Record the results of SC-001 to SC-006 in a "Results" section of `specs/109-extension-file-streaming/spec.md`
      (measured values and the system each was measured on), tick the tasks here, and set the spec's status to match the
      state of the stages.
- [ ] T043 Run the quickstart once through (steps 1 to 4) on a clean checkout of `main` with all stages merged, run
      `pnpm exec prettier --check .` from the checkout's directory, and fix what is left.

---

## Dependencies and order

- **Phase 2** blocks every story; T006 is a hard gate.
- **US1** (T014-T025) needs Phase 2 and blocks US2, US3 and US4 because they share `open_stream` and the per-frame count
  of T018.
- **US2** (T026-T028) needs US1; it adds tests and checks, almost no code.
- **US3** (T029-T032) and **US4** (T033-T038) need US1 and are independent of each other.
- **SDK** (T039-T040) needs the contract and a merged host stage; it can run in parallel with C and D.
- Inside a story, tests come first and must fail before the implementation.

## Parallel opportunities

- Phase 2: T003 with T007 and T009 (three different files); T004 and T005 after T003.
- US1: T015 and T016 together (two test files); T017 in parallel with T018 once the tests exist.
- US3 and US4 in two worktrees at once after PR B.
- T041 in parallel with anything in stage H.

## Implementation strategy

1. Do stage A and read the probe result before anything else; it is cheap and decides whether the design stands.
2. Stage B is the MVP (US1 and US2): reading big files and playing them. Ship it, then use it with a real emulator extension
   (spec SC-006) before spending time on C and D.
3. C follows from Android demand; D is last by the operator's decision (clarification 2026-12-04).
4. The SDK follows the host: a function exists in the SDK only once the host method it calls is merged.
