# Implementation Plan: Big files stream to extensions

**Branch**: `docs/109-extension-file-streaming` | **Date**: 2026-12-04 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/109-extension-file-streaming/spec.md`

## Summary

An extension asks the host to open a file it may read and gets back a size and an address on the local media server of
spec 044. It reads any range with `fetch`, or gives the address to a video or audio element. The host authorizes the
open exactly as `read_file` does, then holds the open file (not its path), so the check stays true for the life of the
stream and the size is fixed at opening. Streams belong to the frame, end with it, with a revoked permission, a released
drive and the vault session, and are limited to 16 per frame. The frame's policy gets the server's origin with its own
extension's id as a path prefix, and nothing else. Writing big files is four bridge calls (open, append, finish, abort) onto a temporary file that replaces
the target only on finish. The reasoning is in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (rust-version 1.95) in `src-tauri`; TypeScript for the end-to-end scenario. The SDK
(own repository) changes separately.

**Primary Dependencies**: Existing only: `tokio` (with `fs`, `io-util`), `tokio-util` (with `io`), `futures`,
`async-trait`, `uuid`, `base64`, `serde_json`, `tauri` and `tauri-plugin-fs` (through `files::picked::Opener`). No new
crate (`StreamReader` is in the enabled `io` feature of `tokio-util`).

**Storage**: Files on the device; state in memory (`FsState`). Nothing in the vault database.

**Testing**: `cargo test` with tests in separate `*_tests.rs` files next to their module, as the repository does; the
end-to-end suite in `scripts/e2e/scenarios/`; the platform probe (`platform_probe.rs`, built with the `platform-probe`
feature) for the frame-to-server question (research R5).

**Target Platform**: Linux, macOS, Windows (paths, documents picked by path) and Android (documents; no free paths,
`FsEnvironment::free_paths` is false). iOS has the same restriction as Android and is not a target of the probe.

**Project Type**: Desktop and mobile app (Tauri); this feature is host code plus a contract for the SDK.

**Performance Goals**: The targets of the spec: 2 GiB read with under 64 MiB growth of the app's memory; a 1 GB video
starts under 2 s and a jump under 1 s; 1 GiB written with under 64 MiB growth (SC-001, SC-002, SC-005).

**Constraints**: One buffer of 256 KiB per running request (spec 044 FR-013); at most 16 streams and write sessions per
frame; no file larger than 500 lines; the frame reaches no address but its own streams (FR-009).

**Scale/Scope**: One person, a handful of extensions with a few frames each; six new bridge methods; about four new
source files with their test files, and small changes in seven existing ones (listed below).

## Graphify-first consultation (spaex principle)

The checkout is a linked worktree, so the fork-point snapshot of the graph was used as it is (no refresh). Broad
queries returned mostly unrelated agent-browser nodes; the narrower ones named the right modules, whose source was then
read. Candidates evaluated for the new named artifacts:

| New artifact                            | Candidates evaluated                                            | Decision                                                                                                                                                                                                                                 |
| --------------------------------------- | --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `OpenFileSource` (files/streaming_open) | `LocalFileSource`, `BytesSource`, `StorageFileSource`           | New, next to them: `LocalFileSource` reopens by path on every range, which breaks the check at the real target (research R2); the others do not read a local file. It implements the same `StreamingSource`.                             |
| `FileStreams` (extensions/fs/streams)   | `Watches` (extensions/fs/watch), `FsState.documents`            | New: `Watches` holds watchers keyed by extension and rule, not handles keyed by frame. It follows `Watches`' lifecycle (end with frame, end by revocation) and extends `frame_closed` and `end_revoked_watches` instead of copying them. |
| `WriteSessions` (extensions/fs/writes)  | `ops::write_file`, `picked::write`, `remote_storage` piece size | New: nothing writes in parts today. Reuses `authorize`, the piece-size rule of `remote_storage.rs` and the scratch folder of `FsEnvironment`.                                                                                            |
| Stream address                          | `MediaServer::register_file`, `release_tab`, `release_under`    | Reused as they are; one accessor for the server's origin is added.                                                                                                                                                                       |

## Constitution Check

_GATE: passed before Phase 0; re-checked after Phase 1 design (below)._

Two sources apply: `.specify/memory/constitution.md` (version 1.4.0) and the composed constitution in `.spaex/`.

| Principle / rule                                                  | Status | Note                                                                                                                                                 |
| ----------------------------------------------------------------- | ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| No secrets in git                                                 | Pass   | No keys, tokens or credentials are written; stream tokens are runtime values.                                                                        |
| No local absolute paths in versioned files                        | Pass   | The artifacts of this spec contain none.                                                                                                             |
| Project identity, cross-repo pins, external sources               | Pass   | The SDK is named by repository, not referenced by content; nothing is imported.                                                                      |
| Self-modifying instructions review-gated                          | Pass   | No skill, constitution or permission file is changed.                                                                                                |
| Phasing discipline (later-phase work waits for its prerequisites) | Pass   | The prerequisites, the extension host (spec 017) and the media server (spec 044), are built and in use; `plans/README.md` has the row for this spec. |
| Relay unavailability never blocks local work                      | Pass   | Everything is local.                                                                                                                                 |
| No concealment in agent output                                    | Pass   |                                                                                                                                                      |
| Work in a repository-local worktree on a topic branch             | Pass   | `.worktrees/109-extension-file-streaming`.                                                                                                           |
| Files up to about 500 lines, tests in separate files              | Pass   | New code in new files; tests in `*_tests.rs`; the allowlist table's own header allows it to grow.                                                    |
| Conventional Commits, PR to `main`, no squash                     | Pass   | Applies to the implementation PRs.                                                                                                                   |
| No agent self-reference in artifacts                              | Pass   |                                                                                                                                                      |
| Graphify before new named artifacts                               | Pass   | See the table above.                                                                                                                                 |
| Lazy-senior ladder (reuse before new)                             | Pass   | Server, tokens, lifecycle hooks, authorization and limits are reused; the two new sources of state are the minimum.                                  |

Post-design re-check: no change. Complexity Tracking stays empty.

## Project Structure

### Documentation (this feature)

```text
specs/109-extension-file-streaming/
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── bridge-methods.md    # six bridge methods
│   └── stream-address.md    # what is specific to extension frames
├── checklists/requirements.md
└── tasks.md             # Phase 2 (/speckit-tasks, not created here)
```

### Source Code (repository root)

```text
src-tauri/src/
├── files/
│   ├── streaming.rs             # unchanged: the StreamingSource trait
│   ├── streaming_open.rs        # NEW: OpenFileSource, positional reads on an open file
│   ├── streaming_open_tests.rs  # NEW
│   └── media/server.rs          # + origin() accessor
├── extensions/
│   ├── fs/
│   │   ├── mod.rs               # FsState gains streams, writes; frame_closed and
│   │   │                        #   end_revoked_watches end them; media server handed in
│   │   ├── streams.rs           # NEW: FileStreams, open_stream, close_stream, limit
│   │   ├── streams_tests.rs     # NEW
│   │   ├── writes.rs            # NEW: WriteSessions, write_open/append/finish/abort
│   │   ├── writes_tests.rs      # NEW
│   │   └── ops.rs               # the "file too large" message points to the stream
│   ├── bridge/allowlist.rs      # + six rows
│   ├── protocol/csp.rs          # policy() takes the stream origin
│   ├── protocol/csp_tests.rs    # + cases
│   └── registry/start.rs        # passes the origin when a bundle's policy is built
└── lib.rs                       # gives the media server's origin to the host

scripts/e2e/scenarios/extension-file-streams.test.ts   # NEW, with a fixture extension
specs/017-extension-host/contracts/bridge.md           # filesystem row: the six names
```

**Structure Decision**: Everything extends the module that already owns files for extensions
(`src-tauri/src/extensions/fs/`) and the existing streaming layer (`src-tauri/src/files/`). No new top-level module.
The SDK change is a separate repository and follows the host (FR-014).

## Delivery order

1. **Probe** (research R5): the frame-to-server question on four systems. Everything below depends on it; if one system
   refuses, the plan is revised for that system before any host code.
2. **Origin and policy**: `MediaServer::origin()`, `csp::policy` with the stream origin, `start.rs`, `lib.rs`. Alone
   it changes no behavior (no stream exists yet) and is tested by the policy tests.
3. **Read stream, paths** (stories 1 and 2): `OpenFileSource`, `FileStreams`, the two read methods, lifecycle and
   revocation, the limit, tests. The first demonstrable slice.
4. **Read stream, documents** (story 3): the document branch of `open_stream`; seekability check; a device check on
   Android.
5. **Write sessions** (story 4, last by the clarification): four methods, temporary file, finish, abort, cleanup.
6. **SDK and end to end**: the SDK functions in their repository; the e2e scenario; the 017 contract row.

Each step is its own pull request from a topic branch; steps 3 to 5 can be reviewed independently.

## Risks and open points

- **R5 (frame to server)** is unverified on WebView2 and Android; step 1 exists for it.
- **Seekability of documents** depends on the provider (research R2); a provider that gives a pipe is refused with a
  clear error. Known only on a device.
- **Temporary files after a crash or a vault lock**: both end the process, so nothing deletes the unfinished file; no
  sweep next to the target (research R7); the name makes them recognizable. The target is never changed.
- **The address is a secret, bound to the extension** (spec FR-004): it carries the extension's id, and the policy and
  the server both hold to it. The server cannot tell which frame of the extension asks; a frame that hands its address
  on to a frame of the same extension hands the access on.
- **Development frames** keep their own policy; streams may be blocked there (quickstart).
- **Analysis findings applied** (spec clarifications): the address is a secret and not an identity (FR-004), a vault lock
  ends the process, and SC-001, SC-002 and SC-005 name how they are measured.
- **Spec amendments made while planning** (confirmed by the operator, listed in the spec's clarifications): FR-003 now
  limits bridge answers only; FR-015 says a stream holds the file, not its name; writing in parts is for paths, not
  documents.

## Complexity Tracking

No constitution violation to justify.
