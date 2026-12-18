# Test extension `local-data` (spec 112, T055)

The extension of the e2e scene `local-data-extension`. Its bundle `../local-data.xt` is built and signed by
`tests/extension_e2e_fixtures.rs` with the fixtures' test key; there is no build step.

| File            | Role                                                                        |
| --------------- | --------------------------------------------------------------------------- |
| `manifest.json` | The manifest; `localData.clearable` declares `cache_no_sync` safe to delete |
| `index.html`    | Entry page, no code                                                         |

Its migration (written by the builder) creates two device-local tables with one row each:
`cache_no_sync`, declared safe (kind `extension-cache:<id>`), and `keys_no_sync`, not declared (kind
`extension-data:<id>`, deletable only at the person's own risk). After a change:

```sh
HAEX_WRITE_E2E_FIXTURES=1 cargo test --manifest-path src-tauri/Cargo.toml --test extension_e2e_fixtures
```
