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
