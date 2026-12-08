# Research: Frontend Onboarding

**Status**: Draft. Captures the rationale behind decisions in [`spec.md`](./spec.md) and [`plan.md`](./plan.md). Written alongside the spec so future readers can see what was considered and why.

## Origin

The frontend stack + landing flow was refined during a brainstorming session on 2026-09-04 (see this repo's `.claude/` transcript if retained). Two prior documents set the surrounding scope:

- [`docs/design/founding.md`](../../docs/design/founding.md) — full architecture (identity, transport planes, MCP).
- [`docs/plans/2026-09-04-v1-scope-design.md`](../../docs/plans/2026-09-04-v1-scope-design.md) — v1 scope line + identity/storage revisions.

This spec is the first surface-level feature spec; it consumes decisions from both.

## UI-Framework decision: shadcn-vue vs `@nuxt/ui`

`haex-vault 2.x (Legacy)` uses `@nuxt/ui` v4 (`package.json` deps, `UApp`, `UButton`, `UDrawer` throughout `src/`). The natural default for "orientate haex-vault at haex-vault 2.x UI/UX" would be `@nuxt/ui` — same component set, near-zero Look/Feel work, tight Tailwind v4 integration.

The operator chose **shadcn-vue** instead. Consequences accepted:

- Look/Feel of haex-vault 2.x is a _target_, not a _derivation_. Achieved by borrowing haex-vault 2.x's layout structure, spacing, and copy hierarchy, but with shadcn-vue's own visual defaults as the starting palette.
- Component maintenance: shadcn-vue is copy-in, so every added component is source we own and update deliberately. `@nuxt/ui` upgrades via `pnpm update`.
- More design control up front, more design work up front. Acceptable because haex-vault's surface is smaller than haex-vault 2.x's, so the upfront cost is bounded.

## Storage-file model: multi-file, single-active

`founding.md` §2.2 says "device equals relay equals Tauri application" — read strictly, that means one install holds exactly one federation state. During brainstorming this was refined to:

> **The active SQLite DB equals the running Nostr relay equals the running iroh peer equals the active instance.** The Tauri app is a container that may hold multiple `.db` files on disk, with exactly one active at a time.

Rationale:

- Portability. `.db` files are the natural export/backup unit (SQLCipher single-file), and haex-vault has no other export mechanism (nor needs one). Being able to hold several files without switching installs makes migration between machines trivial.
- Symmetric with `haex-vault 2.x`, which manages a `vaults/` directory the same way.
- Cost: two DBs open simultaneously would collide on relay ports and iroh endpoints. Enforcing single-active in `AppState` prevents that structurally.

This revision does not touch `founding.md`'s trust boundaries — the _active_ instance still binds one identity to one relay to one iroh peer.

## File-handling: haex-vault 2.x pattern verbatim

Studied [`haex-vault 2.x src-tauri/src/database/paths.rs`](../../../../haex-vault-legacy/src-tauri/src/database/paths.rs) and [`haex-vault 2.x src/stores/vault/lastVaults.ts`](../../../../haex-vault-legacy/src/stores/vault/lastVaults.ts). Adopted decisions:

- Files under `<AppLocalData>/instances/`. Backend resolves paths; frontend passes only names.
- Rust ensures the directory exists on every path resolution (haex-vault 2.x does this — cheap and idempotent).
- List is a directory scan, not a persisted JSON. This removes an entire class of drift bugs between persisted list metadata and actual files. Changes outside haex-vault are unsupported in v1 and become visible only on the next scan; in-scope imports go through the backend command and trigger a scan through `instance-list-changed`.
- Backend emits `instance-list-changed` on every mutation; frontend Pinia store subscribes.
- Soft-delete (`.trash/` subdirectory) is the only destructive path exposed in v1.

Departures from haex-vault 2.x:

- No `Import` component that reads a `.kdbx`-style file — haex-vault's "Öffnen" is the closest analog and always copies (never imports/converts).
- No `Connect` component talking to a sync backend — haex-vault's "Verbinden" is peer-pairing.
- No "recent" list that differs from "all instances" — the two are the same list, sorted by last-access.
- The backend refreshes the database mtime after each successful unlock; that mtime is the persisted `lastAccess` value returned by `list_instances`.

## QR scanner: single-stack `html5-qrcode` on every platform

QR and text entry carry the same opaque pairing-token string. The scanner uses `html5-qrcode` over the standard `navigator.mediaDevices.getUserMedia()` Web API on every platform Tauri targets — desktop (Linux/macOS/Windows) and mobile (Android/iOS). Rationale:

- **Consistency with haex-vault 2.x.** haex-vault 2.x ships `html5-qrcode` and targets the same platform matrix; matching keeps knowledge, patched versions, and issue-space shared.
- **No desktop path for `@tauri-apps/plugin-barcode-scanner`.** That plugin is mobile-only (MLKit on Android, Vision on iOS). Adopting it as the primary would force a dual-stack solution — two libraries, doubled tests, and platform-branching in `ConnectSheet` — for a QR-decoded string that is byte-identical on either path.
- **`getUserMedia` works in Tauri WebViews.** Android's system WebView (Chromium ≥ 43) supports it once the app has requested and received the OS `CAMERA` runtime grant and the WebView's `PermissionRequest` handler allows only `RESOURCE_VIDEO_CAPTURE`; iOS's WKWebView supports it from iOS 14.3 given `NSCameraUsageDescription`. The Android manifest declaration alone is insufficient because the runtime grant and WebView permission bridge are also required.

A single idempotent cleanup path awaits `stop()` before clearing the canvas on every exit path: successful decode, Sheet close, component unmount, and startup failure. If startup never reached the running state, the failed `stop()` is tolerated and cleanup completes without throwing.

Permission denial or unavailable hardware never blocks pairing because the text field remains available on every platform.

**Contingency plan.** If a concrete Tauri-WebView `getUserMedia` regression on a target OS/version emerges in E2E or field use and cannot be resolved via manifest/permission fixes, add `@tauri-apps/plugin-barcode-scanner` behind a runtime feature detect as a mobile fallback — not a rewrite, just a wrapping call in `ConnectSheet`'s scan-start path. This is not v1 work.

References: [Html5Qrcode lifecycle](https://scanapp.org/html5-qrcode-docs/docs/apis/classes/Html5Qrcode).

## `@nuxt/icon` local-bundle configuration

`@nuxt/icon`'s default `server` mode fetches icons from `api.iconify.design` at runtime. That is a hard non-starter for haex-vault: SC-006 requires zero external CDN traffic, and the app must be usable fully offline.

Chosen configuration:

```ts
icon: {
  mode: 'svg',
  serverBundle: false,
  clientBundle: { scan: true, includeCustomCollections: true },
}
```

With `@iconify-json/lucide` installed as a dependency, `@nuxt/icon`'s scan-mode reads all `<Icon name="lucide:xxx" />` occurrences at build time and inlines the SVG data from `node_modules/@iconify-json/lucide/icons.json`. No runtime request is made. A Playwright test asserts this (T066).

## Component auto-import with `pathPrefix: true`

Chosen (per operator direction) over explicit imports. Trade-offs:

- Pro: no import boilerplate in templates; renaming a component is one file operation.
- Pro: matches Nuxt community convention; readable for anyone familiar with Nuxt.
- Con: IDE navigation ("go to definition") is slightly worse; component discovery relies on the auto-import registry being reflected in the TS server.
- Con: name collisions require directory renames, not import-alias tweaks.

Net: the operator has weighed this and chosen auto-import. Documenting so future contributors don't relitigate.

## No copy-to-clipboard for paper-seed (Historical — superseded for v1)

This decision belongs to the superseded paper-seed onboarding design. V1 Genesis
has no paper-seed display or confirmation step; backup recovery opens the
copied database directly, without rekey or restore pairing. The direct-copy
flow authenticates with the copied vault identity and reuses or mints the local
`known_devices` row during pre-HLC bootstrap.

Paper-seed is displayed for the operator to _record physically_. Copy-to-clipboard would:

- Leave the seed in the clipboard history and any clipboard manager.
- Enable a silent screen-capture-based exfiltration if the host is compromised.
- The old design's "sole federation-scope recovery secret" property from `v1-scope-design.md §4` was superseded with that model.

Cost: manual transcription is slower. Acceptable for a one-time genesis step. If operators push back post-v1, a "reveal for 30s and clear clipboard" flow is one option.

## What is intentionally NOT in this spec

- Federation view (`/federation/<name>` beyond a placeholder page). Own spec.
- LLM chat UI, MCP surfaces, per-device policy screens. Own specs.
- Biometric unlock (`@choochmeque/tauri-plugin-biometry-api` in haex-vault 2.x). Post-v1.
- Instance rename / merge / export. Post-v1; export is intentionally absent (see above).
- List removal while retaining the file. The list is a directory scan with no exclusion metadata, so the only removal action is deleting the vault (`delete_instance`, R-D1).
- Filesystem watcher on `<AppLocalData>/instances/`. All v1 mutations go through Tauri commands that emit `instance-list-changed`; no CLI, share-intent bypass, or third-party file-manager path is in scope. If one is later added, a watcher can reuse the event topic and payload envelope, with its producer and reason added explicitly to the event contract.
- Tour / onboarding walkthrough (`driver.js` in haex-vault 2.x). Post-v1.
- Font choice + hosting. Assumed system-font stack for v1; if we later add a custom font, it MUST ship locally (same SC-006 rule).

## Amendment 2026-12-06: Vault löschen (User Story 6, FR-023a–f)

### R-D1: Removal order and the lock

- **Decision**: Probe the vault's lock (`vault_lock::probe`), and while holding it write the `.pending` marker and remove `vault.db`; then release the lock and hand the rest to `cleanup::take_back`.
- **Rationale**: `take_back` removes the vault folder crash-safely: it keeps `.pending` while removing every other entry and removes the marker only immediately before removing the now-empty folder. If any entry cannot be removed, startup cleanup (`cleanup_orphans_in_dir`) can resume from the marker. The marker hides the vault from `list_instances` and `open_instance` at once. Removing `vault.db` before releasing the lock closes the window in which another process, which passed `open_instance`'s marker check and waits in `retry_while_locked`, could open a half-deleted vault: it finds no database, and `open_instance` never creates one (`create_if_missing = false`). The `.lock` file itself goes only after the guard is dropped, because Windows does not remove a file that is still open.
- **Alternatives considered**: renaming the folder to a hidden `.deleting-<name>` first (a second hiding mechanism next to the marker the startup cleanup already understands); `remove_dir_all` while holding the lock (fails on Windows for the open `.lock`); app trash `vaults/.trash/` and the OS trash (rejected by the operator on 2026-12-06: an invisible store of old vaults, and no OS trash on Android).

### R-D2: Errors

- **Decision**: Reuse `InvalidName`, `InstanceActive`, `NotFound`, `VaultAlreadyOpenElsewhere` and `Io`; no new variant. `VaultAlreadyOpenElsewhere` already has a localized message.
- **Alternatives considered**: a dedicated `VaultInUse`, which would duplicate `VaultAlreadyOpenElsewhere`'s meaning.

### R-D3: Confirmation by typed name, no passphrase

- **Decision**: The dialog asks for the vault's name and enables deletion only on an exact match (`typed === name`, no trimming, case-sensitive). The list carries no alias (`InstanceInfo.alias` is `null`), so the name shown is the name typed.
- **Rationale**: Clarification 2026-12-06: a passphrase adds nothing a file manager does not bypass, and would make a vault with a forgotten passphrase undeletable in the app. Without unlocking, the app cannot know whether this is the only copy or the only main device, so the dialog warns about both in general terms.

### R-D4: UI placement

- **Decision**: The start button of `UiSelectAction` (haex-ui 0.4.0: `start-icon` `Trash2`, `start-label`, `start-hover="destructive"`) at the start of the field in `OnboardingInstancesSelect`, opposite "Öffnen", acting on the selected vault; the dialog is a new `OnboardingDeleteVaultDialog` on `ShadcnAlertDialog`, following `ExtensionsRemoveDialog` and `PasswordsEmptyTrashDialog` (destructive `UiButton` with `loading`, `toast.error(errString(e))` on failure, no success message).
- **Alternatives considered**: a separate `UiButtonDelete` beside the field (the first build, 2026-12-06: the pinned haex-ui layer had no second action inside `UiSelectAction`; replaced on 2026-12-08 once haex-ui 0.4.0 added the start button, so both actions belong to the one field); a delete icon per dropdown item (operator chose a button beside the field).

### R-D5: Known ceiling: Android phone-contacts sync list

`contacts-phone-vaults.json` (spec 051 FR-027) lists the vaults syncing with the phone's address book by vault public key. Without unlocking, `delete_instance` cannot know the key (`.vault-id` holds only its SHA-256), so a deleted vault's entry stays. This is an explicit exception to FR-023b: deletion removes all vault-local data it can identify, but preserves this device-wide sync hint. The file is documented as a hint; the stale entry can only make the "another vault already syncs" notice appear for a later vault on that phone. Follow-up: store the fingerprint beside the key in that list, or let the notice ignore keys whose vault is no longer on the device.
