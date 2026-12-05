# Quickstart: checking big-file streams (spec 109)

Run every command through the devShell of the repository (`nix develop --command ...`), from the checkout you work
in. Cargo needs the host bridge: `nix develop --command scripts/with-nix-host-bridge.sh cargo <args>`.

## 1. Unit and integration tests (Rust)

```text
cargo test --lib extensions::fs::streams
cargo test --lib extensions::fs::writes
cargo test --lib files::streaming_open
cargo test --lib extensions::protocol::csp
```

What they must show (spec scenario in brackets):

- a granted folder streams a file; every case `read_file` is tested for gives the same decision for `open_stream`: ask,
  refused, a document of another frame, a link to a file elsewhere, a folder or a device [SC-003];
- a range at the end read first, then one at the start, both correct [US1.3];
- a link swapped for another file after opening does not change what is read [R2];
- the size at opening stays: grown file, shrunk file, deleted file, and a zero-byte file [FR-015];
- a file over 4 GiB (a sparse file made with `set_len`) is read correctly at a position past 2^32;
- a stream whose frame closes while a range is being served ends that request and answers `404` afterwards;
- the 17th stream or write session of a frame is refused, ending one makes room [FR-007];
- closing the frame, revoking the permission and releasing the drive end the stream; a token of an ended stream is
  `404` [SC-004];
- a write session: pieces in order produce the file; a wrong offset is refused; an abort or a frame closed midway
  leaves the old file byte for byte [US4, SC-005];
- the frame's policy has the server's origin with its extension's id as path prefix in `media-src` and `connect-src`,
  and no other directive changed; the server serves a token only under its owner's id [FR-004, FR-009].

## 2. Platform probe (first, before anything else is built on it)

Build with the `platform-probe` feature and run the probe for a frame in the `haex-ext` sandbox on Linux, macOS,
Windows and Android: `fetch` with `Range`, then a `<video>` that seeks, against a fixture served by the media server.
If one system refuses, record it in `research.md` R5 and stop there before the host work.

## 3. By hand, with a big file

**How to measure** (so the numbers of SC-001, SC-002 and SC-005 mean the same on every system):

- Memory is the combined resident set size of the HaexVault process and its web view processes for SC-001 and SC-005,
  sampled once a second from the start of the read to its end, minus the value sampled at idle just before. Per-process
  values are also reported to help locate growth. The fixture extension reads parts of at most 8 MiB, hashes each and drops
  it; one that keeps the parts measures itself, not the host.
- A video _starts_ when the `playing` event fires, counted from the moment `src` is set. A jump is counted from the
  assignment to `currentTime` to the moment the video is playing again: after `seeked`, not seeking, enough data, not paused and the position moving (a quick seek never fires `playing`).

1. Create a 2 GiB file with known content in a folder, for example from a seeded generator, and note its checksum.
2. Open an extension that reads the file as a stream in parts and prints the checksum of what it read.
3. Compare the checksums. While it runs, watch the combined memory of the app and web view processes: it must not grow by
   more than 64 MiB over idle
   [SC-001].
4. Open a 1 GB video through an extension; it must start in under 2 s and a jump to the middle must start in under
   1 s [SC-002].
5. Write 1 GiB in parts, compare the checksum, then abort a second write over the same file halfway and compare
   again: the file must be unchanged [SC-005].

Development frames (spec 017 US12) use the policy of their own server; if streaming is blocked there, check that policy
first.

## 4. End to end

A scenario in `scripts/e2e/scenarios/` with a fixture extension that opens a stream, reads a range and closes the tab;
after the tab closes the address must answer `404`. It runs on the platforms the suite already covers.
