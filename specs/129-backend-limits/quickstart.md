# Quickstart: seeing the limits work

Checks that need no real extension use the test components of spec 110 (`src-tauri/src/extensions/backend/fixtures.rs`).

1. **Unit:** in `src-tauri/`, `cargo test --lib extensions::backend::effective`,
   `cargo test --lib extensions::registry::backend_limits` and `cargo test --lib extensions::backend::bounds_tests` cover
   the order of resolution, the ceiling table, the ranges, and the bounds that stop `forever` and `grow`.
2. **Install:** install the `backend-echo` bundle of the vault-sdk with `"resources": { "wallClockMs": 120000, "memoryMiB": 256 }`
   added to its manifest. The dialog shows 120 seconds and 256 MiB, marked above the default. Install, call it, and change the
   run time in the extension's settings; the next call uses it.
3. **Update:** install a version that asks for `300000`. The dialog asks again; without ticking, the install is refused.
4. **Ceiling:** on a device with little memory, request 2048 MiB. The dialog says this device gives less.
5. **Two devices:** set 30 s on one device. The other device still shows its own effective run time.
