# Test extension `backend-test` (spec 110, T057)

The extension of the e2e scene `extension-backend` (quickstart §4 of `specs/110-wasm-extension-backend`). Its page is the
probe's page (`../probe.html`, `../probe.js`: `window.probe.request(method, params)` over haex-vault's port), so the scene
calls `extension_backend_call` the way a frame does. Its bundle `../backend-test.xt` is built and signed by
`tests/extension_e2e_fixtures.rs` with the fixtures' test key.

| File                   | Role                                                                                                    |
| ---------------------- | ------------------------------------------------------------------------------------------------------- |
| `manifest.json`        | The manifest with the `backend` block; no permissions                                                   |
| `backend-src/`         | The Rust crate of the component (`transform`, `loop`, `wait`, `activity`, `foreign`), its own workspace |
| `backend/backend.wasm` | The component built from `backend-src/` by `backend-src/build.sh`, committed                            |

`backend/backend.wasm` is a component of `haex:backend@0.1.0` built for `wasm32-unknown-unknown` (not `wasip2`, whose
standard library imports `wasi:` interfaces that install refuses). `backend-src/wit/world.wit` is a copy of
`src-tauri/src/extensions/backend/world.wit` and `backend-src/src/host.rs` a copy of the example of the vault-sdk
(`examples/backend-echo`, commit of the SDK at the time of writing: the `host.call` wrapper only).

To rebuild: `nix develop ~/Projekte/vault-sdk --command nix shell nixpkgs#wasm-tools --command backend-src/build.sh`
(the SDK's dev shell has the target and `lld`), then
`HAEX_WRITE_E2E_FIXTURES=1 cargo test --test extension_e2e_fixtures` to rewrite `../backend-test.xt`.
