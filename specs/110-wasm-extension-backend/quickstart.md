# Quickstart: running and checking the backend

How to see the feature work and which checks to run. The sources are not written yet; this is the path the tasks
produce, and each step names the check that proves it.

## 1. Run the unit tests (no wasm toolchain needed)

The test components are WebAssembly text in `src-tauri/src/extensions/backend/fixtures/*.wat`; the tests compile them
with wasmtime's `wat` feature.

Run every command through the devShell and the host bridge (`nix develop --command scripts/with-nix-gl.sh ...`); a
bare `cargo` is not found or is another version than CI uses.

```sh
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::backend
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::bridge::backend_methods
```

Expected: the fixtures `echo`, `loop`, `grow`, `host_call`, `recursion`, `prompt_then_write` and `bad_json` each pass
their case (a result, `timeout`/`out_of_cpu`, `out_of_memory`, a host call result, `8000`, a repeat that writes twice,
`invalid_result`).

### Parity and bounded host calls (amendment of 2026-12-12)

```sh
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::bridge::backend_methods
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::backend::host_runner
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::backend::clock
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib vault_gate
```

Expected: parity holds for every method but `extension_backend_call`; a stalled host call ends the invocation with
`timeout` within a second of the limit; a dialog answered late returns its answer; `request_close` ends invocation,
shell and watch. A backend that calls `extension_web_fetch` or a file method behaves as the frame does with the same
grant.

## 2. Check the refusals at install

```sh
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::backend::install_check
nix develop --command scripts/with-nix-gl.sh cargo test -p haex --lib extensions::registry::install
```

Expected: a valid block installs; a missing file, an unlisted world, an invalid component and a component that does not
fit the world are each refused with their kind and path (US4).

## 3. Build a real component (author side)

With the vault-sdk release that has the `backend` check:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown   # a crate that implements `handle` of haex:backend@0.1.0
wasm-tools component new target/wasm32-unknown-unknown/release/<crate>.wasm -o backend/backend.wasm
```

The second step turns the module into a component (the bindings of `wit-bindgen` carry its interface). Build for
`wasm32-unknown-unknown`, **not** `wasm32-wasip2`: the standard library of a `wasip2` build imports `wasi:` interfaces
(the example backend imported twelve, such as `wasi:cli/environment` and `wasi:io/streams`, though it never uses them),
this interface provides none of them, and install refuses such a component. The `unknown-unknown` component imports only
`haex:backend/host`.

Then package it with the `haex` tool of the vault-sdk: the `.wasm` is a file of the bundle and the manifest's `backend`
block names it.

The crate implements `handle(invocation: String) -> Result<String, String>` and calls the host through the SDK's typed
wrapper over `host.call`. The wrapper and the template crate come with the vault-sdk change (stage A).

## 4. See it in the app (desktop)

1. Install the test bundle that carries the echo-and-transform component.
2. Open the extension; its page calls `backend.call("transform", {...})` and shows the result.
3. Call it twice; the second answer shows no memory of the first (SC-005).
4. Start the `wait` variant (it reads the extension's storage in a loop): the call ends with `timeout` within a second of
   the limit while the vault stays responsive (SC-002). Start the `loop` variant (pure computation): it ends with
   `out_of_cpu` after its fuel is spent, or with `timeout` on a device slow enough to reach the limit first.
5. Start the variant that reads a table of another extension: the permission dialog opens in the extension's name; deny
   it and the call ends with `permission_denied`; allow it and the repeat succeeds.
6. Update or remove the extension while a long call runs: the vault asks first; follow §4b.
7. A variant that calls `extension_web_fetch` for an address the extension may reach: it returns the response. For an
   address it may not reach: the same permission dialog as from the frame, in the extension's name.
8. A variant that opens a file picker and waits: answer after more than the wall-clock limit and it still returns.
9. Start a variant that opens a shell session and a file watch, then lock or close the vault: both are gone and the
   vault finishes closing.

The same steps are the rig scene; its place and shape follow spec 108's end-to-end scenario.

### 4a. Closing the last tab (amendment, research R15)

1. Use the variant that starts a shell session and a file watch, then close its tab: the question names the extension and
   "1 shell, 1 file watch". Choose "end": both are gone.
2. Repeat and choose "keep": the tab closes, Settings > Extensions > Background services lists both under
   the extension's name, ending one from the list ends it.
3. Repeat and choose "stay": the tab stays and nothing ends. Reload the tab: no question.
4. Close the tab of an extension without a backend that runs a shell: no question, the shell ends as before.

### 4b. Disabling while a call runs (amendment, research R16)

1. Use the variant whose backend call takes several seconds. Start it, then disable the extension: the dialog offers wait, end
   now and cancel. Choose "wait": the call returns its result, then the extension is disabled.
2. Repeat and choose "end now": the call ends with `cancelled` and the extension is disabled at once. Repeat and choose
   "cancel": nothing changes.
3. Repeat with an update and with a removal. Disable while nothing runs: no question.

## 5. Android

Run steps 1 and 4 on the Android vault after the spike (research R11). SC-008 closes when the same bundle runs there
without a second build.
