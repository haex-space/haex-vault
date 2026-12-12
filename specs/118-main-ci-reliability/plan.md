# Implementation Plan: Reliable main CI

**Branch**: `fix/main-ci` | **Date**: 2026-12-10 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/118-main-ci-reliability/spec.md`

## Summary

The cached Android emulator snapshot restores a wall clock about 13 hours behind the CI runner. Android end-to-end scenarios then sign short-lived Blossom authorization with a stale time, and the runner's Blossom server rejects it as expired. Align and verify the emulator clock at the start of each Android E2E shard. Remove documentation-only and pull-request filters so every CI event runs the full existing check set.

## Technical Context

**Language/Version**: Bash on the Ubuntu 24.04 GitHub Actions runner; Android API 35 emulator.

**Primary Dependencies**: Android Debug Bridge, Android Toybox `date`, existing emulator `su` support.

**Storage**: N/A.

**Testing**: `bash -n scripts/ci/android-e2e.sh`; run the focused Android scenarios `chat-two-vaults` and `extension-encrypted-folder`, followed by the full Android E2E shards and current CI workflow.

**Target Platform**: GitHub Actions Android E2E runners.

**Project Type**: CI and test harness.

**Performance Goals**: Clock correction and verification complete in under five seconds before the E2E suite starts.

**Constraints**: All existing checks run for documentation and code changes on pull requests and pushes to `main`. A clock that cannot be synchronized must fail with a clear setup error. No test job or required gate is skipped or weakened.

**Scale/Scope**: One emulator per Android E2E shard; three shards in the current workflow.

## Constitution Check

- **Spaex/repo-local worktree**: Pass. Work is isolated in `.worktrees/fix-main-ci` on a topic branch.
- **Pull request and commit conventions**: Pass when landed through a PR with Conventional Commit messages and the configured non-squash merge strategy.
- **No secrets or machine-local paths**: Pass. The change uses the CI host's runtime clock and Android's existing shell access; no credentials or machine paths are stored.
- **Test placement**: Pass. No production test code is added; validation remains in the existing CI E2E harness.
- **Spec Kit constitution**: Pass. No UI, external secret, persistent data model, or cross-repository reference is introduced.

## Reuse

### Reused as it is

- The existing workflow jobs, matrices and required gates in `.github/workflows/ci.yml`; they run for pull requests and pushes alike, including documentation-only changes.
- Existing `adb` and emulator root access used by `scripts/ci/android-e2e.sh` and `scripts/e2e/lib/platform/adb.ts`.

### Extended

- `scripts/ci/android-e2e.sh`: add one preflight block to set and verify the emulator clock before each shard.
- `.github/workflows/ci.yml`: enable the full existing suite for documentation-only changes and pull requests, including Android E2E and platform checks.

### New

- None. This is setup logic in the existing Android E2E entry script; no new named helper or module is needed.

## UI Building Blocks

design: this feature has no user-facing UI, nothing to check.

## Project Structure

### Documentation (this feature)

```text
specs/118-main-ci-reliability/
├── spec.md
├── plan.md
├── research.md
├── quickstart.md
└── checklists/requirements.md
```

### Source Code

```text
scripts/ci/android-e2e.sh  # synchronize and verify emulator wall clock before scenarios
  .github/workflows/ci.yml  # full current suite runs for every PR and main push
```

**Structure Decision**: Extend the existing Android shard entry script so every shard receives the same preflight. Keep workflow triggers, test selection, required check names and platform matrices unchanged while removing conditions that skipped jobs on pull requests or documentation-only changes.

## Phase 0: Research

See [research.md](research.md). The failure artifacts and existing Blossom authorization contract identify stale emulator wall time as the repository-controlled cause. Android Toybox supports setting the system time from a Unix timestamp with `date -u -s @<seconds>`; the emulator already exposes root through `su 0` for existing CI setup.

## Phase 1: Design

- At the start of `android-e2e.sh`, capture the host UTC epoch.
- Turn off automatic time updates for the test emulator, set the Android system clock from that epoch using Toybox `date`, then read the device epoch again.
- Compare the post-set device time against a fresh host epoch. Log both values and the drift. Exit non-zero with a specific message if the absolute drift exceeds five seconds.
- Start the existing health logging and E2E command only after the preflight succeeds.
- Preserve CI event filters, test selection, retries, required check names and platform matrices. Remove documentation-based and pull-request-only job skips so the complete suite runs on all supported events.

No persisted data model, user-facing contract, or public API changes are needed. Validation runs the two affected Android scenarios and the full CI workflow, including documentation-only pull requests.

## Complexity Tracking

No constitution violations or additional architectural components.
