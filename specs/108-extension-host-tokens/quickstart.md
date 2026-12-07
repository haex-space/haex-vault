# Quickstart: verify the host side by hand

Run from the stage's branch in a haex-vault checkout. Stage C needs step 1 merged (haextension#194 to #197) and an
extension that extends the layer and uses an SDK with the field.

## 1. The context carries the map (stage A)

```sh
CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_INCREMENTAL=0 systemd-run --user --scope -q \
  -p MemoryMax=10G -p MemorySwapMax=0 cargo test --manifest-path src-tauri/Cargo.toml --lib -j 1 extensions::
```

with the new tests: `set_context` with a map, `extension_context_get` returns it under `tokens`; an unchanged context
reports unchanged; a bad entry is dropped; an oversized map is bounded. In `tauri dev`, log the SDK's `context` in an
open extension: it shows `tokens`.

## 2. The map equals haex-vault's own colours (stage A)

`pnpm check:extensions` and `pnpm check:appearance`. The check builds the map for the defaults, each preset and a very
light and a very dark custom accent, in both schemes, and compares every value with `derive(...)`; no name is
`secondary`, `tertiary`, `accent` or `sidebar-accent`.

## 3. Changes arrive, bursts are limited (stage A)

In `tauri dev` open an extension, change the accent in the settings: its context updates (log the SDK's
`context:changed`). Drag a control for 5 seconds: no more than about 10 changes a second, and the last value matches
the settings. Switch the scheme, and (setting `system`) the operating system's scheme: the context follows.

## 4. The SDK type (stage B)

In the SDK repository: `pnpm typecheck && pnpm test`. A host without `tokens` leaves the field absent.

## 5. End to end (stage C)

An extension that extends the layer (haex-notes after step 4, or a scratch one): change the accent in haex-vault; the
extension's main-action colour changes within a second, no reload. Reload the tab after a change: no jump from the
default. Reset the appearance: the extension returns to the defaults. Record the result in this spec.

### Verified (2026-12-07)

Run on a Linux debug build of the host (main at `eb732859c`) in the end-to-end rig (a throw-away scenario, not
committed), with `haex-mail` (SDK 6.3.0, extends the layer) built from haextension `390d6bb` and loaded in developer
mode from a local static server. Result:

- First frame: the extension's inline `--primary` equals the host's, and the painted colour equals the host's.
- Accent change (`green`): the extension showed the host's new primary after 26 ms, no reload, painted colour changed
  and equals the host's.
- Reload of the frame: the first value seen is the host's green, not the default.
- Reset of the appearance: the extension returned to the default and equals the host's.
- `haex-notes` (SDK 5.4.2, from before the field, extends the layer) mounted and stayed mounted over an accent change
  without an error. Its context carries the extra field, and the layer's plugin applied it, so such an extension
  follows the host too; the SDK does not strip it. An extension that does not extend the layer ignores the field.

Limits: the rig polls, so it cannot see a frame between its creation and its first paint. "No jump on reload" is shown
as: the first value the rig can read is already the host's. Only the iframe mode was run; the native webview mode was
not. The window of the host was an `xvfb` screen, not a real display.
