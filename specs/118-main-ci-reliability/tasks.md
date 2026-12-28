# Tasks: Reliable main CI

- [x] T001 Confirm the Android shard script is the common entry point for all E2E shards and identify CI conditions that skip checks for pull requests and documentation-only changes.
- [x] T002 Add an Android emulator clock preflight to `scripts/ci/android-e2e.sh` that disables auto-time, sets UTC from the runner, logs drift, and fails above five seconds.
- [x] T003 Remove documentation-only and pull-request skips from `.github/workflows/ci.yml` so all existing suites run on every CI event.
      Superseded for pull requests by FR-011 of the spec: without the label `full-ci` the heavy suites are deferred.
- [x] T004 Run shell syntax and workflow validation; review the diff to confirm all jobs and checks remain enabled.
- [ ] T005 Run the focused Android E2E scenarios and full CI workflow on the branch; investigate any failures.
