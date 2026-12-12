# Validation: Reliable main CI

## Prerequisites

- An Android API 35 emulator started and visible to `adb`.
- The debug APK produced by the Android build job.
- The repository's Android E2E prerequisites, including `E2E_CHROMEDRIVER` and the Linux test tools.

## Focused regression scenarios

Run the Android shard entry point for the two scenarios present in the failed artifact:

```sh
E2E_SCENARIO_FILTER=chat-two-vaults scripts/ci/android-e2e.sh 1 3 <path-to-debug-apk>
E2E_SCENARIO_FILTER=extension-encrypted-folder scripts/ci/android-e2e.sh 1 3 <path-to-debug-apk>
```

Each run must print the host and emulator UTC timestamps, report drift of at most five seconds, and pass the selected scenario. If the device time cannot be corrected, setup must stop before the E2E scenarios with an explicit clock-drift error.

## Full validation

Run all three Android E2E shards through `.github/workflows/ci.yml`, then run the full workflow on a documentation-only pull request and push. Both runs must execute the same Android, Rust, desktop E2E and platform jobs as a code-changing main push.
