# Tasks: Controller mode, part 1 — dialogs and folder choice

**Input**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: included for the pure modules, the shim and the host side, as the repository does.

## Phase 1: Setup

- [x] T001 Add the script `check:controller` (`node --test scripts/check-controller-*.ts`) to `package.json` and run it in
      `.github/workflows/ci.yml` beside `check:files`

## Phase 2: Foundational (blocks all stories)

- [x] T002 [P] Write failing tests in `scripts/check-controller-pad.ts` for `contracts/controller.md`: button edges; a
      button or direction down at open is ignored until released; A and B ignored for 500 ms; repeat 400/120 ms; left stick
      as directions; a pad without the standard mapping ignored; a vanished pad ends presses without events; two pads both operate; a pad that appears with a button down counts as down at open
- [x] T003 [P] Write failing tests in `scripts/check-controller-spatial.ts`: nearest control in each direction from
      rectangles, no wrap-around, nothing found keeps the current one
- [x] T004 [P] Implement `src/lib/controller/pad.ts` (pure: pad snapshot and time in, events out) until T002 passes
- [x] T005 [P] Implement `src/lib/controller/spatial.ts` (pure) until T003 passes
- [x] T006 Implement `src/composables/useControllerDialog.ts`: `useControllerDialog({ root, open, key, back })`, a stack of open and
      visible dialogs (a `key` change starts lock, held buttons and focus over; test with two queued prompts), `requestAnimationFrame` polling only while the stack is not empty (FR-001), topmost `dialog`, `alertdialog`
      or `listbox` in the DOM, focus start at `data-controller-initial`, focus moves with scroll into view, a list that marks
      itself as virtual is moved through by index (it says which row is focused and scrolls to it), A (`click()`, or
      the key a select or listbox listens for), B (Escape for an open list, else `back`), LB/RB page, mode on and off as in
      `data-model.md` including "button held at open" (research R5), an export that says whether a dialog is open
- [x] T007 [P] Write failing tests that run the shim: `scripts/check-controller-shim.ts` takes `SHIM` out of
      `src-tauri/src/extensions/protocol/shim.rs`, runs it in a `node:vm` context with a fake window, port and pad, and
      checks masking while `held`, masking after `held: false` until all buttons are up, and untouched pads otherwise
- [x] T008 Extend `SHIM` in `src-tauri/src/extensions/protocol/shim.rs`: on `{type:'controller', held}` over the frame
      port, `navigator.getGamepads` returns the same pads with all buttons released and axes 0, also after `held: false`
      until all buttons are up once; return copies, and keep the live `event.gamepad` of `gamepadconnected` from the
      extension while held; verify in the running app that a game that keeps that object sees nothing (research R2)
- [x] T009 Send `controller` from `src/composables/useExtensionFrame.ts` with `shimChannel.post` on every change of the
      open state of T006 and on every `hello` of the shim

**Checkpoint**: a registered dialog can be operated and no extension reacts behind it.

## Phase 3: User Story 1 — Choose a folder by controller (P1) 🎯 MVP

**Goal**: haex-vault's own folder dialog for extensions, operable by controller, mouse and keyboard.

**Independent test**: quickstart §1–§3.

- [x] T010 [P] [US1] Write failing tests in `src-tauri/src/extensions/fs/folder_requests_tests.rs`: answer, cancel, wait
      limit, frame end, unknown id, two frames at once
- [x] T011 [US1] Implement `src-tauri/src/extensions/fs/folder_requests.rs` (pending requests, waiting with `recv_answer`,
      events `extension-folder-request` and `extension-folder-ended`, the latter on every end, as in `contracts/folder-request.md`) until T010 passes
- [x] T012 [US1] Hold the requests in `src-tauri/src/extensions/host.rs` and include them in `drop_dialogs_of` and
      `has_open_dialog`
- [x] T013 [US1] Give `DialogRequest` the asking frame and extension in `src-tauri/src/extensions/fs/dialogs.rs`, set them
      in `dialogs/picking.rs` and in `save_files` (purpose read or save N files), and make `TauriDialogs::pick_folder` ask through T011 instead of the system dialog; keep
      `FakeDialogs` in `fs/test_support.rs` compiling
- [x] T014 [US1] Add the command `extension_folder_resolve` in `src-tauri/src/extensions/commands/frames.rs`, register it
      in `src-tauri/src/invoke_handler.rs`, not on the extension allowlist;
      a protected path is answered with an error and the request stays open (tree reach for reading, path reach for saving;
      tests for home in both cases)
- [x] T015 [P] [US1] Write a failing migration and registry test, then add the table
      `extension_folder_choices_no_sync` with the next free migration number beside
      `src-tauri/src/identity/migrations_link_resume.rs`, registered in `identity/migrations.rs`
- [x] T016 [US1] List the table in `src-tauri/src/local_data/registry.rs` and delete an extension's row in
      `src-tauri/src/extensions/registry/purge.rs`; add the texts the spec 112 page needs to `src/i18n/locales/{de,en}.json`
- [x] T017 [US1] In `src-tauri/src/extensions/fs/dialogs/picking.rs`: start folder is `defaultPath`, else the remembered
      one, else none; skip one that is missing or protected; remember the folder after the grant;
      `save_files` in `dialogs.rs` does the same, remembering after its path-reach check passed; tests beside the existing
      fs tests
- [x] T018 [P] [US1] Move the places-and-drives rows of `src/components/files/FolderPicker.vue` into
      `src/lib/files/devicePlaces.ts` with a test `scripts/check-files-device-places.ts`; the picker uses it
- [x] T019 [US1] Implement `src/composables/useFolderRequests.ts`: listens for the two events, queues requests, resolves
      with `extension_folder_resolve`
- [x] T020 [US1] Build `src/components/extensions/FolderRequestDialog.vue` on `UiDrawerModal`: extension name, "may read
      this folder", given title, places and drives, `SidebarRow` list (virtual for large folders), up, hidden-folder switch,
      create folder (mouse and keyboard), take, cancel; list folders and links to folders, hide entries with `haexOwned` or `encrypted`;
      say what the extension gets (read, or save N files); show the refusal of a protected folder and stay open; start with
      the focus on a folder row or cancel, never take or create;
      up goes to the parent until the place or drive the folder lies in, then to the overview, also when the dialog
      started deeper; the virtual list marks itself for T006 (test in `scripts/check-controller-folder-list.ts` of the pure
      index and parent logic in `src/lib/files/folderTrail.ts`); loading, empty and unreadable states; B goes up and selects the
      folder left, at the overview cancels; registers with `useControllerDialog`; texts in `src/i18n/locales/{de,en}.json`
- [x] T021 [US1] Mount it beside `ExtensionsPermissionRequestDialog` in `src/components/wm/Desktop.vue`; on
      `extension-folder-ended`, `src/composables/useExtensionFrame.ts` focuses its iframe, as `answerDialog` does, but only when the ended request is the one whose dialog was shown and no other folder dialog is open
- [ ] T022 [US1] Run quickstart §1–§3 in the built app with a controller

## Phase 4: User Story 2 — Answer prompts by controller (P2)

**Goal**: every dialog of FR-009 can be left and answered by controller.

**Independent test**: quickstart §4.

Each task: register with `useControllerDialog`, `back` = the non-granting answer, `data-controller-initial` on a
non-granting control.

- [x] T023 [US2] `src/components/extensions/PermissionRequestDialog.vue`
- [ ] T024 [P] [US2] `src/components/extensions/{PeerInvitationDialog,ModelReplacementDialog}.vue`
- [ ] T025 [P] [US2] `src/components/extensions/{FrameDialog,StorageDialog}.vue` (also works with
      `useFrameDialogFocus`, which puts the keyboard on confirm: the controller starts on cancel)
- [ ] T026 [P] [US2] `src/components/agents/{RegistrationDialog,CallRequestDialog}.vue`,
      `src/components/agentBrowser/PromptDialog.vue`
- [ ] T027 [P] [US2] `src/components/browserBridge/{ApprovalDialog,PresenceDialog,WriteAccessDialog}.vue`
- [ ] T028 [P] [US2] `src/components/assistant/NoticeDialog.vue`, `src/components/files/AgentPermissionDialog.vue`,
      `src/components/StorageCredentialsModal.vue`
- [ ] T038 [P] [US2] `src/components/extensions/EncryptedFolderChooser.vue`, `src/components/wm/CloseConfirm.vue`
- [ ] T039 [P] [US2] `src/components/files/{ShareConfirmDialog,SyncRuleConfirmDialog}.vue`,
      `src/components/contacts/ShareConfirmDialog.vue`, `src/components/mail/LinkDialog.vue`
- [ ] T029 [US2] Open each dialog of T023–T028, T038 and T039 and leave it by controller; check every control, text fields included, is
      reached, including selects, switches, checkboxes and radio groups; fix activation in `useControllerDialog.ts` where one
      does not react (quickstart §4)

## Phase 5: User Story 3 — The mode shows itself (P3)

**Goal**: focus ring and hint bar appear with the controller and disappear with mouse or keyboard.

**Independent test**: open a dialog, press a controller button, then click.

- [x] T030 [P] [US3] Add the focus treatment for `[data-controller-mode] :focus` with the ring token to
      `src/assets/css/tailwind.css`; the composable of T006 sets the attribute
- [x] T031 [P] [US3] (as `UiControllerHints` and `lib/controller/names.ts` in `@haex-space/ui`) Build `src/components/controller/HintBar.vue`: directions, A, B with what they do, symbols by maker
      (a pure function in `src/lib/controller/symbols.ts`, tested in `scripts/check-controller-symbols.ts`); texts in `src/i18n/locales/{de,en}.json`
- [x] T032 [US3] Mount the hint bar in `src/components/wm/Desktop.vue`, above dialog overlays, not catching pointer input
- [ ] T033 [US3] Add to `DESIGN.md` §4 the folder request dialog and the hint bar, and to §6 the controller mode (a person
      reviews and merges this)

## Phase 6: Polish

- [ ] T034 Run `cargo test`, `check:controller`, `check:files`, `check:templates`, `check:design`, lint and type check
- [ ] T035 Soak test with the real controller for 30 minutes (quickstart §5, research R8); on a hang, save the stacks and
      diagnose before release
- [ ] T036 Unplug test, and quickstart §1, §4, §6 on Windows and macOS (needs those machines)
- [x] T037 Remove the gamepad notice of haex-arcade in the `haextension` repository

## Phase 7: One scheme (FR-019, FR-020)

- [x] T040 Move `pad.ts`, `spatial.ts` and the composable of T006 to `@haex-space/ui` as `useController`, with the scheme in
      `lib/controller/scheme.ts`; haex-vault and haex-arcade use it and lose their own code
- [x] T041 Hand the scheme to extensions: `src/composables/useExtensionFrame.ts` and `SHIM` in `shim.rs`, tested in
      `scripts/check-controller-shim.ts`
- [x] T042 `src/composables/useControllerSettings.ts` and `src/components/settings/ControllerView.vue`
- [x] T043 Use the released `@haex-space/ui` with `useController` in `package.json`
- [ ] T044 haex-doom: confirm and back of the engine's menus by the scheme (repository `haextension`)

## Dependencies & Execution Order

Phase 1 → Phase 2 → stories. US1, US2 and US3 need only Phase 2; US1 is first. T016 needs T015; T017 needs T013 and T015;
T020 needs T018 and T019. T035 needs a person with the controller.

## Parallel

T002/T003, T004/T005; T010, T015, T018 in US1; T024–T028, T038, T039 in US2; T030/T031 in US3.

## Implementation Strategy

MVP: Phases 1–3 remove the dead end. Then US2, then US3. One pull request per phase group (1–2, 3, 4–6); `DESIGN.md` is in
the last one.
