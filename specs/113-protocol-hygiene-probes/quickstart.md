# Quickstart: Protocol-hygiene probes for local models

## See it work in the app

1. Start the app in a dev vault with a local model installed that has never been loaded on this device (or install one).
2. Pick the model in the chat. The status line reads "Checking <model> for first use…" with a **Skip** button, and the
   message field is held. After the checks the model is offered and you can write.
3. Pick another model and then the first again after every check has a result: no checks, no wait (the results hold).
4. Open **Settings → Models → <model>**: each check shows passed, failed, skipped or error, the speed in tokens per
   second, and **Run again**.
5. During the initial check, press **Skip**: the model is offered at once and finished checks are kept. Load it again:
   missing checks run; after they finish, another load does not wait. Once the settings page has **Run again** (PR C), use
   it to repeat the checks; skipping that run keeps the previous result for each unfinished check.
6. Replace the model file (update or import): the next load runs all checks again.

## Run the tests

```sh
# in the dev shell, from the repo root
cargo --manifest-path src-tauri/Cargo.toml test -p haex model_checks # verdicts over recorded outputs, store, migration
cargo --manifest-path src-tauri/Cargo.toml test -p haex formats      # leftover_markup and the pinned marker digest
node --test scripts/check-model-checks.ts        # label and hint logic
```

## Measure a real model (manual)

```sh
cargo --manifest-path src-tauri/Cargo.toml test -p haex model_checks_measure -- --ignored --nocapture
```

The ignored test loads the model named by `HAEX_MODEL_CHECK_GGUF`, runs the four checks, and prints per check: status,
tokens, milliseconds, and the total. Run it once on a CPU-only build with Qwen3-4B; the token caps in
[research.md](research.md) R4 and SC-002 (2 minutes) are set from it.

## Add a recorded output

1. Capture the raw text a model wrote for one of the fixed requests (the answer before any parsing).
2. Save it in `src-tauri/src/chat/model_checks/fixtures/<format>/<name>.txt` with the expected status and kind in the first
   line (`# passed`, `# failed leaked_tool_call`, …).
3. The fixture test pushes the text through the engine's output parser and the verdict and compares.

## A new output format

Implement `ChatFormat` with its `marker()`, `stray_markers()` and `thinking()`; the checks pick the markers up from `FORMATS`.
Bump `OUTPUT_SUPPORT_VERSION` in the same change (the digest test fails until you do).
