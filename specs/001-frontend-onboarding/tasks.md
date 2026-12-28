---
description: 'Task list for the frontend-onboarding feature (spec 001)'
---

# Tasks: Frontend Onboarding — Landing, Create, Open, Connect

**Input**: Design documents from `specs/001-frontend-onboarding/`
**Prerequisites**: [`spec.md`](./spec.md), [`plan.md`](./plan.md), [`contracts/tauri-commands.md`](./contracts/tauri-commands.md), [`contracts/events.md`](./contracts/events.md), [`contracts/types.md`](./contracts/types.md)

**External dependency**:

- [`haex-crdt` at `1c069ef0ea19143af2748f40fc41cba05c94dbe1` (`Cargo.toml`, package 0.4.0)](https://github.com/haexmas/haex-crdt/blob/1c069ef0ea19143af2748f40fc41cba05c94dbe1/Cargo.toml) is the pinned implementation dependency for runtime tasks. Frontend-only scaffold tasks (T001..T010) do not depend on it.

**V1 contract note**: The paper-seed display/confirmation tasks and the US5
Recover phase are historical and not implementation work. Implement Genesis as
a fresh vault identity; imported databases open directly, with the
`DatabaseBootstrap` hook reusing or inserting a `known_devices` row keyed by
the installation UUID and returning the vault-device UUID for HLC. The
installation UUID is the immutable row identity carried in CRDT `row_pks`,
not a mutable column update.
Do
not implement `PaperSeedDisplay`, `paper_seed`, `root_fingerprint`, or
`CreateMode::Recover` from this task list.

**Tests**: E2E tests are IN scope (SC-006 and SC-007 depend on them). Vitest for stores, composables, and the `html5-qrcode` scanner lifecycle in `ConnectSheet` is IN scope. Rust `cargo test` for command handlers is IN scope. Other pure UI component tests are OUT of scope for this slice because their behavior is covered by E2E.

**Organization**: Tasks are grouped by user story (US1..US5 from `spec.md`). Setup + Foundational phases are shared; user stories are as independent as they can practically be, given they share the Landing page.

> **State on 2026-12-24**: The feature is built (see `spec.md`); this list was not kept up to
> date and later specs (013, 024, 042, 043, 085) replaced parts of it. An unticked box does not
> mean the work is missing; do not run this list as open work.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies).
- **[Story]**: `US1..US5` per spec; `-` for shared work.

## Path Conventions

Paths follow [`plan.md → Project Structure`](./plan.md).

---

## Phase 1: Setup (Shared Infrastructure)

- [x] **T001** [-] Initialize Nuxt 4 project in repo root: `pnpm create nuxt@latest . --package-manager pnpm --git-init false`; set `ssr: false` in `nuxt.config.ts`.
- [ ] **T002** [-] Add Tauri to the project: `cargo tauri init` under `src-tauri/`; wire up `pnpm tauri` script in `package.json`.
- [ ] **T003** [P] [-] Install Tailwind v4 via `@tailwindcss/vite` (NOT `@nuxtjs/tailwindcss` — that module tracks v3). Create `src/assets/css/tailwind.css` with `@import 'tailwindcss'` and shadcn-vue CSS variables. Register the Vite plugin in `nuxt.config.ts` and add `css: ['~/assets/css/tailwind.css']`.
- [ ] **T004** [P] [-] Install shadcn-vue: `pnpm dlx shadcn-vue@latest init` — writes `components.json`, creates `src/lib/utils.ts` with `cn()` helper. Verify `components.json` points aliases at `~/components`, `~/lib/utils`.
- [ ] **T005** [P] [-] Add shadcn-vue components: `pnpm dlx shadcn-vue@latest add button card sheet dialog input label radio-group sonner`. Verify auto-import pathPrefix names: `<UiButton>`, `<UiSheet>`, etc.
- [ ] **T006** [P] [-] Install and configure `@nuxt/icon` with local Lucide bundle: install `@iconify-json/lucide` as dependency; configure `nuxt.config.ts` with `icon: { mode: 'svg', serverBundle: false, clientBundle: { scan: true, includeCustomCollections: true } }`. Add a Playwright network-assertion smoke test that fails if the built app requests `api.iconify.design` (satisfies SC-006).
- [ ] **T007** [P] [-] Install and configure `@nuxtjs/i18n` with `de` (default) and `en` locales; create `src/i18n/locales/{de,en}.json` with an initial `landing`, `errors`, `onboarding` namespace tree; enable per-component `<i18n lang="yaml">` blocks (haex-vault 2.x (Legacy) pattern).
- [ ] **T008** [P] [-] Install `@pinia/nuxt` and `@vueuse/nuxt`; add both to `modules`. Create empty `src/stores/instances.ts` (Pinia setup store) as a placeholder — filled in T014.
- [ ] **T009** [-] Configure Nuxt component auto-import with `pathPrefix: true`: `components: [{ path: '~/components', pathPrefix: true }]` in `nuxt.config.ts`. Verify by adding a placeholder `src/components/ui/button/Button.vue` and using `<UiButton />` in `app.vue` without an import.
- [ ] **T010** [P] [-] Set up ts-rs binding pipeline: add `ts-rs` to `src-tauri/Cargo.toml`; add `pnpm generate:ts-types` script matching haex-vault 2.x's; add `@bindings/*` path alias to `tsconfig.json` resolving to `src/types/bindings/*`; ensure the generated dir is git-tracked and CI checks it against a fresh regeneration.

**Checkpoint**: Phase 1 complete → Nuxt app boots to a blank shell with Tailwind, shadcn-vue, i18n, Pinia, `@nuxt/icon`, and pathPrefix auto-import all working; Tauri window opens; ts-rs pipeline in place. No `haex-crdt` needed yet.

---

## Phase 2: Foundational (Blocking Prerequisites)

**⚠️ CRITICAL**: No user story work can begin until this phase is complete. All tasks in this phase depend on `haex-crdt` being importable.

- [x] **T011** [-] Add `haex-crdt` as a git dependency in `src-tauri/Cargo.toml`, pinned to `1c069ef0ea19143af2748f40fc41cba05c94dbe1`, and commit the resolved lockfile. Verify a minimal `Database::open(DatabaseConfig)` compiles with `DatabaseConfig::bootstrap`.
- [ ] **T012** [-] Implement `src-tauri/src/instances/paths.rs` mirroring [`haex-vault 2.x paths.rs`](../../../../haex-vault-legacy/src-tauri/src/database/paths.rs): `get_instance_path(name)`, `get_instances_directory()` — resolves against `BaseDirectory::AppLocalData`, creates directory if missing.
- [ ] **T013** [-] Implement `src-tauri/src/error.rs` with the `HaexError` enum per [`contracts/tauri-commands.md`](./contracts/tauri-commands.md). Add `#[derive(TS)]` and export.
- [ ] **T014** [-] Implement `src-tauri/src/state.rs`: `AppState { active_instance: Mutex<Option<ActiveInstanceHandle>> }`. `ActiveInstanceHandle` holds the `haex-crdt` handle and shutdown senders for the Nostr relay + iroh peer. Register in `main.rs::manage`.
- [ ] **T015** [-] Implement `src-tauri/src/instances/events.rs::emit_instance_list_changed(app, reason, affected)` and wire the AppHandle plumbing.
- [ ] **T016** [-] Implement `src-tauri/src/instances/list.rs::list_instances` per contract. Treat the database mtime as the persisted `lastAccess` value, sort by it desc, and filter out `.trash/`, hidden files, and pending Genesis files. `#[tauri::command]` registered in `main.rs`. Add coverage that a successful `open_instance` mtime refresh changes list ordering.
- [ ] **T017** [-] Implement `src-tauri/src/instances/crud.rs::close_instance` per contract, including `AppHandle` event emission. Idempotent. `#[tauri::command]` registered. `open_instance` reuses the same shutdown path while holding the state lock for an atomic switch.
- [ ] **T018** [-] Wire up frontend `src/composables/useInstance.ts` skeleton: exposes `openAsync`, `createAsync`, `pairRestoredAsync`, `closeAsync`, `importAsync`, `trashAsync`. Each wraps a single `invoke(...)` and re-throws typed errors.
- [ ] **T019** [-] Fill `src/stores/instances.ts` (Pinia): `instances` ref, `activeInstance` ref, `syncAsync()` calling `list_instances`, event listener for `instance-list-changed` calling `syncAsync()`. Test with Vitest that a fake emitted event triggers a re-sync.
- [ ] **T020** [-] Implement `src/app.vue`: root with `<UiSonner />` (toast provider) and `<NuxtPage />`. Add `useHead({ title: 'Haex' })`. Register the i18n locale switcher plumbing (UI element deferred to a later spec).

**Checkpoint**: Phase 2 complete → backend can list, close instances; frontend store loads and reacts to backend events; app.vue renders. Ready for user-story work.

---

## Phase 3: User Story 4 — Zuletzt verwendet + Unlock (Priority: P1) 🎯 MVP

**Rationale for taking US4 before US1**: US4 depends only on Foundational + a placeholder `create_instance` returning a fixture. Starting US4 first exposes the Pinia+Sheet+i18n integration on the simplest possible surface, so US1's more complex flows land on a stable base. Alternative order (US1 first) works too if a team prefers.

**Goal**: Landing page renders the instances list; clicking an item opens the Unlock sheet; correct passphrase navigates to `/federation/<name>`.

**Independent Test**: Seed `<AppLocalData>/instances/` with one throwaway `.db` (created directly via `haex-crdt` test helper), launch the app, unlock. Verify list appears sorted, unlock succeeds, and wrong passphrase shows the dedicated wrong-passphrase error.

### Tests for US4

- [ ] **T021** [P] [US4] `tests/stores/instances.spec.ts`: Vitest — asserts `syncAsync` populates from a mocked `invoke('list_instances')` in `lastAccess` desc order and renders the non-secret `alias` field.
- [ ] **T022** [P] [US4] `e2e/onboarding.spec.ts::"landing shows seeded instances"`: Playwright — with a fixture instance file present, page renders the list.
- [ ] **T023** [P] [US4] `e2e/onboarding.spec.ts::"unlock happy path"`: enter correct passphrase → navigates to `/federation/<name>`.
- [ ] **T024** [P] [US4] `e2e/onboarding.spec.ts::"unlock reports wrong passphrase and missing vault separately"`: enter a wrong passphrase for an existing vault and select a missing vault name — verify the two localized error texts differ.

### Implementation for US4

- [ ] **T025** [US4] Implement `src-tauri/src/instances/crud.rs::open_instance` per contract. Under the state lock, validate the requested instance and SQLCipher credentials before changing any current active runtime; on validation failure, preserve the existing runtime and `AppState.active_instance` unchanged. Pass a `DatabaseBootstrap` implementation to `Database::open`; it reuses or inserts the `known_devices` row keyed by the installation UUID and returns its vault-device UUID for HLC. The installation UUID remains the immutable row identity and is carried in CRDT `row_pks`. Start the requested SQLCipher/relay/iroh runtime as a private candidate while the old runtime remains active; close the old runtime and publish the candidate only after every startup step succeeds. On candidate startup failure, stop only candidate services, drop its handle, and retain the old runtime and `AppState.active_instance`. Permit deletion only after an explicit discard action or conclusive validation that the file is not a haex-vault instance. Preserve typed open failures so the frontend can distinguish `NotFound`, `WrongPassphrase`, storage, and compatibility failures. Add tests for active-instance preservation on validation failure and forced partial startup failure.
- [ ] **T026** [US4] Implement `src/pages/index.vue` landing shell with `<UiLogo />`, welcome text, and slots for CTAs + list. (The version footer was dropped with FR-003, 2026-12-25.)
- [ ] **T027** [P] [US4] Implement `src/components/onboarding/InstancesList.vue`: iterates `useInstancesStore().instances`, renders each with alias + `formatRelativeTime(lastAccess)`, click emits `select(name)`. Empty state hides (FR-004).
- [ ] **T028** [P] [US4] Implement `src/components/onboarding/UnlockSheet.vue`: `<UiSheet>` with masked passphrase field, submit button, inline error area. On submit calls `useInstance.openAsync(name, passphrase)`.
- [ ] **T029** [US4] Wire `InstancesList → UnlockSheet` in `pages/index.vue`. On successful unlock, `navigateTo('/federation/' + name)`; do not call `close_instance` first because `open_instance` owns the atomic switch. Placeholder `pages/federation/[instance].vue` shows "Federation view — not this spec" so the navigation target exists.
- [ ] **T030** [P] [US4] i18n keys: `landing.welcome`, `landing.lastUsed`, `onboarding.unlock.title`, `onboarding.unlock.passphrase`, `onboarding.unlock.submit`, and distinct unlock errors for `WrongPassphrase`, `NotFound`, storage, and compatibility failures, plus the generic fallback `errors.openFailed` (see FR-021).

**Checkpoint**: US4 fully functional. Operator can Unlock an existing instance seeded manually.

---

## Phase 4: User Story 1 — Anlegen (Genesis) (Priority: P1) 🎯 MVP

**Goal**: Anlegen CTA opens the Create sheet; Genesis mode creates a fresh instance with a fresh vault identity. Backup recovery is handled by Öffnen (import + open).

**Independent Test**: On an empty install, click Anlegen, submit valid inputs, and land in the federation view. New file exists in `instances/`; its `vault_identity` singleton and self-`known_devices` row are populated.

### Tests for US1

- [ ] **T031** [P] [US1] `e2e/onboarding.spec.ts::"anlegen genesis happy path"`: click Anlegen → fill name+passphrase+passphrase → submit → arrive at federation view; verify the DB, fresh instance identities, and no creation marker remain.
- [ ] **T032** [P] [US1] `e2e/onboarding.spec.ts::"anlegen name collision blocked"`: seed an instance, try to Anlegen with same name → inline error, no file created.
- [ ] **T033** [P] [US1] `e2e/onboarding.spec.ts::"anlegen interruption discards orphan"`: interrupt Genesis after the database is created but before activation completes, then relaunch and verify startup cleanup removes the Genesis `.pending` marker and sibling file from `list_instances`.
- [ ] **T034** [P] [US1] Rust test: `create_instance` with `CreateMode::Genesis` generates fresh per-instance identities, writes the Genesis `peer_instances` self-record, activates the runtime, and removes any partial database and marker on failure.

### Implementation for US1

- [ ] **T035** [US1] Implement `src-tauri/src/instances/crud.rs::create_instance` per contract — Genesis branch only in this task (Join in later phases). Enforces `NameConflict`, `InvalidName`, `WeakPassphrase`, `InstanceAlreadyActive`. Calls `Database::open` with a `haex_crdt::DatabaseConfig` whose `DatabaseBootstrap` atomically creates the vault identity and self-`known_devices` row; then performs haex-vault-owned Genesis initialization: generate fresh Nostr and iroh identities, write the Genesis `peer_instances` self-record, create and store the `ActiveInstanceHandle`, start the relay and iroh peer, and complete runtime activation before returning the active instance.
- [ ] **T036** [US1] Implement startup orphan-cleanup in `src-tauri/src/main.rs::setup`: on boot, scan `instances/` for incomplete Genesis markers and delete both the marker and sibling `.db`. Also clean up any `.db.importing` files left over by an interrupted `import_instance_file`. Emit `instance-list-changed { reason: 'startup-cleanup' }`.
- [ ] **T037** [P] [US1] Implement `src/components/onboarding/CreateSheet.vue`: `<UiSheet>` with a Genesis form, name field, two passphrase fields with match check, and submit button. On submit call `useInstance.createAsync(...)`.
- [ ] **T040** [P] [US1] Add Anlegen CTA to `pages/index.vue` as the first primary button; wire to open CreateSheet.
- [ ] **T041** [P] [US1] i18n: `onboarding.create.title`, `onboarding.create.name`, `onboarding.create.passphrase`, `onboarding.create.passphraseConfirm`, `onboarding.create.submit`, `errors.nameConflict`, `errors.invalidName`, `errors.weakPassphrase`.

**Checkpoint**: US1 + US4 shipped → haex-vault has a working walking-skeleton for a single device.

---

## Phase 5: User Story 2 — Verbinden (Join federation via pairing) (Priority: P1) 🎯 MVP

**Goal**: Verbinden CTA opens the Connect sheet; scanning/pasting a valid pairing token from a parent device creates a new instance, co-signs the pairing transcript, syncs `haex-crdt`, navigates to federation view.

**Independent Test**: With a second real haex-vault instance acting as parent (or a mocked pairing server for CI), Verbinden a fresh install and observe the `peer_instances` registry contains both devices on both sides.

### Tests for US2

- [ ] **T042** [US2] `e2e/two-device-pairing.spec.ts`: launch two isolated Tauri app instances, have the parent issue a token, paste it into the joiner, verify relay delivery and `haex-crdt` synchronization of mutually signed `peer_instances` records, then send the walking-skeleton ping and assert the pong. This is the MVP acceptance test.
- [ ] **T043** [P] [US2] Rust test: expired token → `PairingTokenInvalid { reason: "expired" }`, no instance file created.
- [ ] **T044** [P] [US2] Rust test: already-consumed token → `PairingTokenInvalid { reason: "already-consumed" }`.
- [ ] **T045** [P] [US2] `e2e/onboarding.spec.ts::"verbinden happy path (mocked backend)"`: two desktop variants — (a) paste the token into the text fallback, submit, and assert navigation; (b) launch Chromium with a deterministic fake-camera video fixture containing a valid QR code so `getUserMedia()` returns a real `MediaStream`, let `html5-qrcode.start()` decode it, submit, and assert navigation. Add close/reopen and decode/close cases that assert every fake-camera `MediaStreamTrack` reaches `ended` before another scanner starts.
- [ ] **T045a** [P] [US2] `tests/components/onboarding/ConnectSheet.spec.ts`: mock `html5-qrcode` at its module boundary. Assert QR decode callbacks populate the same token field used by text input and submit it to `CreateMode::Join`; assert the idempotent cleanup path awaits `stop()` before `clear()` on successful decode, Sheet close, component unmount, and startup failure, and tolerates a scanner that never reached the running state. Cover granted, denied, prompt, and unavailable-camera states while keeping the text fallback usable.
- [ ] **T045b** [US2] Run Android-emulator and iOS-simulator smoke tests for UI, text fallback, and unavailable-camera behavior; simulators without camera input MUST NOT assert QR decoding. Run one real-device acceptance pass per platform to verify WebView camera-permission grant/denial, QR decode into the token field, cleanup on close, close/reopen, successful submit/navigation, and text fallback. Record that the Android merged manifest contains `android.permission.CAMERA` and the iOS bundle contains `NSCameraUsageDescription`.
- [ ] **T045c** [US2] Run packaged desktop acceptance tests for Linux, macOS, and Windows (one supported package per OS) with a fake camera/device harness: verify camera-permission grant and denial fallback, QR decode, `stop()`/`clear()` teardown, close/reopen, and the shared text-token fallback. Keep the package matrix separate from Chromium-only T045 so WebView packaging regressions are caught.

### Implementation for US2

- [ ] **T046** [US2] Implement `src-tauri/src/pairing/join.rs`: token parsing, transcript construction, contact-hint dial into parent's relay, mutual instance-signed `peer_instances` record exchange, and capability/epoch validation. Depends on the presence and peer-record surfaces being present in `haex-crdt` (may require a shim task tracked separately if `haex-crdt` isn't fully there).
- [ ] **T047** [US2] Extend `create_instance` to route `CreateMode::Join` to `pairing::join::run`. On any pre-commit failure, stop candidate services, clear candidate active state, release all database handles, undo or compensate parent-side `peer_instances` publication, remove the database/marker/pending UUID mapping, and only then return the error; keep the direct copied-database retry path in `open_instance` separate.
- [ ] **T048** [P] [US2] Implement `src/components/onboarding/ConnectSheet.vue`: `<UiSheet>` with a live camera preview + QR decoder using `html5-qrcode` on every platform (works via `getUserMedia` in both desktop Tauri WebView and mobile WebView). Fallback text-input for the same token below the scanner. On successful decode, stop the scanner, populate the token field, and enable submit. Keep the text field available during permission denial or camera failure. A single idempotent cleanup path MUST await `stop()` after every `start()` attempt, tolerate the scanner not reaching its running state, and only then call `clear()`; invoke it on successful decode, Sheet close, component unmount, and startup failure.
- [ ] **T049** [P] [US2] Add Verbinden CTA to `pages/index.vue` (third primary button); wire to open ConnectSheet.
- [ ] **T050** [P] [US2] i18n: `onboarding.connect.title`, `onboarding.connect.scan`, `onboarding.connect.cameraPermission`, `onboarding.connect.cameraUnavailable`, `onboarding.connect.token`, `onboarding.connect.submit`, `errors.pairingTokenInvalid`.
- [ ] **T050a** [P] [US2] Add `html5-qrcode` (^2.3.8, matching haex-vault 2.x) to `package.json`. Tauri camera-permission configuration: on Android add `<uses-permission android:name="android.permission.CAMERA" />` to `src-tauri/gen/android/app/src/main/AndroidManifest.xml` and wire the WebView's `PermissionRequest` handler to auto-grant `RESOURCE_VIDEO_CAPTURE` after the OS runtime prompt is accepted; on iOS add `NSCameraUsageDescription` to `Info.plist`. Desktop (Linux/macOS/Windows) uses standard WebRTC — no extra config.

**Checkpoint**: US1 + US2 + US4 shipped → haex-vault v1 walking-skeleton fully reachable via UI. Two devices can be paired end-to-end from a fresh install.

---

## Phase 6: User Story 3 — Öffnen (Import external `.db` file) (Priority: P2)

**Goal**: Öffnen CTA opens the OS file picker; selected `.db` is copied into `<AppLocalData>/instances/`; appears in the list.

**Independent Test**: Import a valid throwaway database from the same installation and verify source untouched, list refreshed, and `known_devices` row reuse by its installation-UUID primary key. Repeat from a second installation and verify a fresh row with a vault-device UUID distinct from the source. Reopening under either installation reuses the same row; no new one is inserted. Verify that the installation UUID is present in the row identity (`row_pks`) of its synced changes and is not accepted as a mutable column update.

### Tests for US3

- [ ] **T051** [P] [US3] Rust tests: (1) `import_instance_file` with a valid throwaway encrypted instance writes and fsyncs the destination file, leaves the source untouched, emits `instance-list-changed { reason: 'imported' }` only after the copy is durable, and cleans up on a mid-copy crash without leaving a partial database that startup would treat as importable; (2) opening an imported copy with the correct passphrase reuses the `known_devices` row keyed by the installation UUID when it came from the same install, otherwise inserts a row with a fresh vault-device UUID, and starts relay/iroh under that identity; (3) reopening the same copy on the same install reuses that row; (4) opening the same copy on a different install (simulated by pointing at a different installation-id file) inserts a second row and returns a different vault-device UUID; (5) scanning a changed `known_devices` row carries its installation UUID in `row_pks`, while a remote change naming that primary key as `column_name` is rejected; (6) an overwrite crash before staged-database rename cannot leave a partial file that opens; startup detects and removes it.
- [ ] **T052** [P] [US3] Rust test: invalid source (not a regular `.db`, structurally unreadable, or wrong extension) rejected before copy; encrypted-page validation is covered at unlock time.
- [ ] **T053** [P] [US3] Rust test: name collision with `ConflictPolicy::Rename` produces `<name>-2.db`; with `Abort` returns `NameConflict`.
- [ ] **T054** [P] [US3] `e2e/onboarding.spec.ts::"öffnen happy path"`: simulate a `plugin-dialog` selection → sheet completes → assert the backend's `instance-list-changed { reason: 'imported' }` event refreshes the new item in the list.

### Implementation for US3

- [ ] **T055** [US3] Implement `src-tauri/src/instances/import.rs::import_instance_file` per contract, including regular-file/extension validation, crash-safe staging (`.db.importing` → atomic rename), conflict handling, and active-target rejection under the state lock. SQLCipher credential validation is deferred to `open_instance`. No rekey, no attestation, no restore marker — `DatabaseBootstrap` reuses a same-installation `known_devices` row keyed by the installation UUID or inserts a new row for another installation and returns its vault-device UUID for HLC.
- [ ] **T056** [P] [US3] Implement `src/components/onboarding/OpenSheet.vue`: `<UiSheet>` with "Datei wählen" button that calls `@tauri-apps/plugin-dialog::open({ filters: [{ name: 'Instance', extensions: ['db'] }] })`. Pass the picker-returned external `source_path` only to `import_instance_file`; show the basename only for privacy and provide an "Importieren" button. Managed instance paths never cross the frontend boundary.
- [ ] **T057** [P] [US3] Add Öffnen CTA to `pages/index.vue` (second primary button, between Anlegen and Verbinden).
- [ ] **T058** [P] [US3] Conflict resolution UI: if `import_instance_file` returns `NameConflict`, show a `<UiDialog>` with three options: Rename (default), Overwrite (requires confirming a checkbox), Cancel. Never silently overwrite; an overwrite targeting the active instance is rejected under the backend state lock until that instance is explicitly closed.
- [ ] **T059** [P] [US3] i18n: `onboarding.open.title`, `onboarding.open.chooseFile`, `onboarding.open.import`, `onboarding.open.conflict.title`, `onboarding.open.conflict.rename`, `onboarding.open.conflict.overwrite`, `onboarding.open.conflict.cancel`, `errors.notAValidInstance`.

**Checkpoint**: US1 + US2 + US3 + US4 shipped → landing has all three CTAs plus Unlock.

---

## Phase 7: User Story 5 — Aus Paper-Seed wiederherstellen (Recover) (Historical — superseded, not a v1 requirement)

All tasks in this phase are retained for history only and MUST NOT be implemented.

**Goal**: The Recover sub-mode of Anlegen is unlocked and functional. Operator enters a paper-seed; fingerprint match is shown; on confirm, an instance is created whose federation-root derives from the seed.

**Independent Test**: With a paper-seed from a prior Genesis run recorded out-of-band, complete Recover on a fresh install; verify the derived fingerprint matches, the instance is created, and the attested-device registry is empty (only this device).

### Tests for US5

- [ ] **T060** [P] [US5] Rust test: valid seed + correct fingerprint → instance created, `root_fingerprint` returned matches.
- [ ] **T061** [P] [US5] Rust test: valid seed + wrong claimed fingerprint → `FingerprintMismatch`, no file created.
- [ ] **T062** [P] [US5] `e2e/onboarding.spec.ts::"recover happy path"`: enter recorded seed → fingerprint shown → confirm → navigation succeeds.

### Implementation for US5

- [ ] **T063** [US5] Extend `create_instance` to route `CreateMode::Recover` to a `pairing::recover` helper. Same orphan-file guarantee.
- [ ] **T064** [US5] Un-disable the Recover radio in `CreateSheet.vue`; conditionally render seed-input field and fingerprint-match display.
- [ ] **T065** [P] [US5] i18n: `onboarding.create.recover.seed`, `onboarding.create.recover.fingerprintExpected`, `onboarding.create.recover.fingerprintActual`, `onboarding.create.recover.mismatch`.

**Checkpoint**: US1..US5 all shipped. Full spec implemented.

---

## Phase 8: Polish & Cross-Cutting

- [ ] **T066** [P] [-] Playwright network-assertion: build the production bundle, load in headless Chromium, assert zero requests to `api.iconify.design`, `fonts.googleapis.com`, `fonts.gstatic.com`, or any host outside the app's own scheme (satisfies SC-006).
- [ ] **T067** [P] [-] Playwright visual snapshot: landing with 0, 1, 10 instances (satisfies SC-007).
- [x] **T068** [-] _(Superseded 2026-12-06 by Phase 9, User Story 6: the trash context menu on `InstancesList` no longer fits the start page's dropdown, and the operator chose permanent deletion with typed-name confirmation; see FR-023a–f.)_
- [ ] **T069** [P] [-] Passphrase strength meter component `<OnboardingPassphraseStrength>` for CreateSheet and ConnectSheet — pure UI, drives `WeakPassphrase` prevention client-side to match the backend policy.
- [ ] **T070** [-] Run [`quickstart.md`](./quickstart.md) end-to-end from a fresh clone; fix any drift; commit updates.
- [ ] **T071** [P] [-] Add `security-review` skill pass over the passphrase / restore-key / token handling paths. Address findings in a follow-up commit.

---

## Phase 9: User Story 6 — Vault löschen (Priority: P2) _(amendment 2026-12-06)_

**Goal**: delete the selected vault permanently from this device, behind a dialog that requires its exact name (FR-023a–f, SC-008/009).

**Independent Test**: two vaults; delete one through the dialog; it leaves the choice, its folder is gone, the other still opens (quickstart § Vault löschen).

**Design**: [plan.md § Amendment 2026-12-06](./plan.md), [research.md R-D1–R-D5](./research.md), contract [`delete_instance`](./contracts/tauri-commands.md), event reason `deleted` in [events.md](./contracts/events.md).

### Tests first (fail before T074)

- [x] T072 [US6] Write `src-tauri/src/instances/delete_tests.rs` (registered from `delete.rs` via `#[cfg(test)] #[path = "delete_tests.rs"] mod tests;`) against `delete_vault(paths: &VaultPaths, name: &str, active: Option<&str>) -> Result<()>`, using `tempfile` folders as in `cleanup_tests.rs`: (a) the folder `vaults/anna/` with `vault.db`, `-wal`, `-shm`, `.lock`, `.vault-id` and files in `agent-browser/`, `chat-files/`, `logs/` is gone afterwards while `vaults/ben/` is byte-for-byte unchanged; (b) `active = Some("anna")` → `InstanceActive`, nothing removed; (c) a held `haex_crdt::DatabaseLock` on `vaults/anna/vault.db` → `VaultAlreadyOpenElsewhere`, nothing removed; (d) `"../ben"`, `""`, `".moving-anna"` → `InvalidName`; (e) missing folder, a folder with `vault.db.pending`, a folder with `vault.db.paused` → `NotFound`, nothing removed; (f) when a leftover cannot be removed (a directory named `vault.db-wal` holding a file, so `remove_file` fails) the call still returns `Ok`, `vault.db` is gone, `vault.db.pending` remains, `list_instances`' filter would skip it, and, once the test has removed that obstacle again, `startup::cleanup_orphans_in_dir` removes the folder.
- [x] T073 [P] [US6] Write the end-to-end scenario `scripts/e2e/scenarios/vault-delete.test.ts` modelled on `vault-file-import.test.ts`: create and lock vaults `anna` and `ben`, each in its own `ctx.startInstance()` (locking ends the process, spec 013); start the app; select `anna` in `landing-vault`; press `select-start-action` (the delete button at the start of `landing-vault`); assert `landing-delete-confirm` is disabled, type `Anna` (still disabled), type `anna` (enabled); confirm; wait until `anna` is no longer an option; assert `vaultFiles(root)` no longer has the folder `anna` and still has `ben`; unlock `ben` with its passphrase.

### Implementation

- [x] T074 [US6] Implement `src-tauri/src/instances/delete.rs`: `delete_vault` per contract steps 1–6 (reuse `validate_instance_name`, `get_pending_marker_path`, `paused::is_paused`, `vault_lock::probe`, `cleanup::take_back`; on a failure in step 5 remove the marker again and return `Io`), and the command `delete_instance(app, state, args: DeleteInstanceArgs)` that resolves `vault_paths(&app)`, passes `state.active_name()?`, runs the core in `spawn_blocking`, and emits `instance-list-changed` with reason `"deleted"` once the database is gone. `DeleteInstanceArgs { name: String }` derives `Deserialize, TS` with `#[ts(export, export_to = "../../src/types/bindings/")]` like the other args. Add `mod delete;` and `pub use delete::delete_instance;` in `src-tauri/src/instances/mod.rs`, register `delete_instance` in the `use instances::{…}` list and the `generate_handler!` in `src-tauri/src/lib.rs`. Make T072 pass.
- [x] T075 [P] [US6] Update the reason list in the doc comment of `InstanceListChanged` in `src-tauri/src/instances/events.rs` (`"deleted"` instead of `"trashed"`), and regenerate the ts-rs binding `src/types/bindings/DeleteInstanceArgs.ts` (`cargo test export_bindings` or the repo's binding step).
- [x] T076 [US6] Add `deleteAsync(args: DeleteInstanceArgs): Promise<void>` (one `invoke('delete_instance', { args })`) to `src/composables/useInstance.ts` and its return object.
- [x] T077 [P] [US6] Add i18n keys under `landing.delete` in `src/i18n/locales/de.json` and `src/i18n/locales/en.json`: `button` (aria label "Vault löschen"), `title` ("„{name}“ löschen?"), `body` (permanent, only on this device, other devices keep their copy), `onlyCopy` (if no other device holds it, the data is lost), `mainDevice` (if this is its only main device, the others can no longer add or remove devices), `typeName` (label: "Zum Bestätigen den Namen der Vault eingeben"), `confirm` ("Endgültig löschen"), `cancel` ("Abbrechen").
- [x] T078 [US6] Create `src/components/onboarding/DeleteVaultDialog.vue` (`<OnboardingDeleteVaultDialog>`): props `name: string`, `v-model:open`; `ShadcnAlertDialog` with title, body, the two warnings, a `UiInput` (`data-testid="landing-delete-name"`) whose text resets on every open; a destructive `UiButton` (`data-testid="landing-delete-confirm"`, `:loading="busy"`, disabled unless `typed === name`) that calls `deleteAsync({ name })`, closes on success and shows `toast.error(errString(e))` on failure; no success message. Follow `src/components/extensions/RemoveDialog.vue`.
- [x] T079 [US6] In `src/components/onboarding/InstancesSelect.vue` use the start button of `UiSelectAction` (`start-icon` `Trash2`, `:start-label="t('landing.delete.button')"`, `start-hover="destructive"`, `:start-disabled="selected === null"`; its hook is `select-start-action`; revised 2026-12-08, first built as a `UiButtonDelete` beside the field) at the start of the field, opening `<OnboardingDeleteVaultDialog :name="selected">`. Update the component's doc comment. The list refreshes through `src/stores/instances.ts`' existing `instance-list-changed` listener; no further wiring.

### Verification

- [x] T080 [US6] Run inside the devShell: `pnpm exec prettier --write` on touched files, `pnpm lint`, `pnpm typecheck`, `pnpm check:onboarding`, `scripts/with-nix-host-bridge.sh cargo test --manifest-path src-tauri/Cargo.toml --lib instances::delete`, `cargo clippy` on the crate, and the e2e scenario `vault-delete`. Walk quickstart § Vault löschen in `pnpm tauri dev`. Report anything not run. — Done 2026-12-07: all checks green locally; `vault-delete` green in CI on the desktop and on Android (run 47772876991; the local WebKitWebDriver 2.54.1 does not match the host WebView 2.52.6). Not run: the walk in `pnpm tauri dev`.

**Checkpoint**: User Story 6 shipped; FR-023a–f and SC-008/009 covered by T072/T073.

---

## Dependencies & Execution Order

### Phase Dependencies

- Setup (Phase 1) → no dependencies, can start immediately (frontend scaffolding alone).
- Foundational (Phase 2) → BLOCKED on `haex-crdt` extraction.
- User stories → BLOCKED on Foundational.
- Polish → depends on the user stories it decorates.

### User Story Dependencies

- **US4** (P1): Depends on Foundational. Chosen first because it exercises the smallest end-to-end path (Pinia + Sheet + i18n + one Tauri command).
- **US1** (P1): Depends on Foundational. Independent of US4 for the backend, but shares the landing page — merge order matters at the CTA level.
- **US2** (P1): Depends on Foundational + US1's `create_instance` skeleton (extends its enum branch). Otherwise independent.
- **US3** (P2): Depends on Foundational only.
- **US5** (P3): Depends on US1 (extends CreateSheet + create_instance).
- **US6** (P2, amendment 2026-12-06): Depends on US4 (the vault choice on the start page) only, which has shipped. Order inside: T072 → T074 → T075/T076 → T078 → T079; T073 and T077 in parallel with the backend.

### Parallel Opportunities

- All Phase 1 setup tasks marked `[P]` can run in parallel by different agents.
- Within a user story, `[P]` tasks target different files.
- US2 and US3 can proceed in parallel once US1's CreateSheet exists (US2 and US3 add sibling CTAs).

---

## Implementation Strategy

### MVP Definition

MVP = US4 + US1 + US2 shipped end-to-end, plus a passing `T042` E2E test using two running Tauri instances, real relay delivery, `haex-crdt` synchronization, and the two-device ping/pong walking-skeleton (`v1-scope-design.md §11`).

### Suggested Incremental Delivery

1. Complete Phase 1 (Setup). Landing page renders "hello Nuxt".
2. Wait on `haex-crdt`. In parallel, add Playwright + Vitest scaffolding.
3. Complete Phase 2 (Foundational). Empty landing shell + working store.
4. Complete Phase 3 (US4). Manual seed → unlock flow works.
5. Complete Phase 4 (US1). Anlegen (Genesis) → Unlock loop is closed.
6. Complete Phase 5 (US2). Two-device walking-skeleton reachable via UI.
7. Complete Phase 6 (US3). Portability.
8. Complete Phase 7 (US5). Recovery.
9. Complete Phase 8 (Polish). Ship v1.
