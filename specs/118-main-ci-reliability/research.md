# Research: Reliable main CI

## Findings

### Cached Android wall clock is stale

- CI run `48521931992` failed in Android E2E shard 2. Its host-side `adb-calls.log` and `emulator-health.txt` use UTC timestamps around `2026-12-10T11:04Z`.
- The Android `logcat.txt` uses device time around `12-09 21:04`, roughly 13 hours earlier. The workflow restores a cached API 35 emulator snapshot from an immutable cache key.
- The `chat-two-vaults` scenario failed twice with `blossom:401|expired`. The Blossom client creates a signed request with a 10-minute validity window (`src-tauri/src/chat/peer/files/blossom.rs`), while the test server validates its expiration against its own clock (`src-tauri/src/chat/peer/files/test_server.rs`). The stale device clock makes a newly signed request already expired to the server.
- Other failures in the same shard included a RustFS `missingRight` storage self-test and a stopped Android process during device sync. These are compatible with the same stale-device environment but need the targeted run to confirm whether clock alignment resolves them.
- The next main run (`48521973970`) passed all three Android E2E shards without an application change addressing these scenarios. This supports a run-environment failure rather than a deterministic source regression.

### Clock-setting interface

- Android's Toybox `date` accepts `-u -s @<UNIXTIME>` to set the system clock; source documentation: [Toybox `date`](https://android.googlesource.com/platform/external/toybox/%2B/master/toys/posix/date.c).
- Existing CI and Android test tooling use `adb shell su 0` for privileged emulator setup, so no new package or permission is needed.
- `scripts/ci/android-e2e.sh` is the single entry point invoked by each Android E2E shard. A preflight there applies uniformly without changing which jobs run.

## Decisions

- Synchronize the emulator clock from the host at the start of every shard instead of removing the cached snapshot. This keeps the cache benefit and makes each test run independent of the snapshot's creation time.
- Verify post-set drift and fail clearly above five seconds. Merely attempting a clock set without checking it could leave the original failure undiagnosed.
- Keep full CI on documentation-only pull requests and pushes. Selective job skipping is explicitly out of scope and contrary to the operator's clarification.
- Do not widen Blossom authorization lifetimes or alter remote-storage permissions. Those changes would mask an incorrect test clock rather than correct the environment.

## Alternatives Considered

- **Skip Android or platform checks for documentation changes**: rejected; the operator requires all current checks to run.
- **Remove emulator snapshot caching**: rejected; it makes each shard colder and slower, and is not required if the test clock is set after restore.
- **Extend signed-request expiration**: rejected; it weakens the behavior under test and cannot address other date-sensitive tests.
