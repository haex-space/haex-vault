---
description: 'Task list for the first-start onboarding, the permissions page and linking this device'
---

# Tasks: First-start onboarding and permissions page

**Input**: [spec.md](spec.md), [plan.md](plan.md) (with its `## Reuse` and `## UI Building Blocks`),
[research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: included, in files of their own. A failing test names what it saw.

**Organization**: by user story, in the order of the pull requests F, A, B, C, D, E of `plan.md`, "Delivery". Story 5 comes
first because it needs nothing else.

## Format: `- [ ] T### [P?] [US#?] Description with file path`

- **[P]**: different files, no dependency on an unfinished task.
- `rs/` stands for `src-tauri/src/`, `plugin/` for `src-tauri/plugins/haex-android/`. All other paths are relative to the
  repository root.
- Everything runs in the Nix dev shell, cargo with targeted tests only.
- A new name that is not in the plan's Reuse section needs a graphify query first.
- Every text comes in `src/i18n/locales/de.json` and `en.json`.

---

## Phase 1: Setup

No setup: the feature adds no dependency and no project structure.

---

## Phase 2: User Story 5 - Linking this device takes a scan and a passphrase (P1, PR F)

**Goal**: scan, passphrase, and the vault opens by itself.

**Independent test**: quickstart, desktop steps 7 and 8, phone steps 9 to 11.

- [x] T001 [US5] Let `LinkVault::create` and `reopen` in `rs/instances/link_vault.rs` take the passphrase as `Arc<Passphrase>`, and let `LinkJoin` in `rs/sync/link/join_task.rs` keep it from `start` and `resume_after_restart` on. Drop it when the link fails or is cancelled, when starting fails and when a new link starts; give it out once, only after `Done`, with the name of the vault. Tests in a file of their own: given out once after `Done`; nothing while the link runs, after a failure and after a cancel.
- [x] T002 [US5] Draw the body of `open_instance` in `rs/instances/open.rs` into a function that takes name and passphrase, without a change in behaviour (needs T001). Add `link_join_open` to `rs/sync/commands/link.rs` and `rs/command_list.rs`, as in `contracts/tauri-commands.md`; a passphrase that was not used is dropped when any vault opens. Test: without a finished link there is nothing to open, so the command answers `InvalidInput` (`rs/sync/link/join_task/kept_tests.rs`).
- [x] T003 [P] [US5] `device_suggested_name` in `rs/device/commands.rs` and `rs/command_list.rs`, from `hostname::suggested_alias`, and `link_join_start` refuses an empty or blank `deviceName` with `InvalidInput` before a vault is created. Tests beside the module's existing ones.
- [x] T004 [US5] Generate the TypeScript types. `src/composables/useDeviceLink.ts` gains `joinOpenAsync` and the suggested name; `src/composables/useLinkJoinState.ts` shows no toast for a finished link (needs T002, T003).
- [x] T005 [US5] Which field of the form gets the focus, as a pure function in `src/lib/sync/linkForm.ts`. The other rules of the steps (which step follows a scan and the entry by hand, going back, what going back clears) are the sheet's own and are tested with it in `scripts/check-link-sheet.ts` (T008).
- [x] T006 [US5] `src/components/onboarding/LinkStart.vue` and `src/components/onboarding/LinkForm.vue`, drawn out of `src/components/onboarding/LinkSheet.vue`, which shows the three steps of `contracts/ui.md` (needs T004, T005). The code stays readable by `src/composables/useLinkFormText.ts`; it no longer knows the accordion with the code.
- [x] T007 [US5] When the link is done, `LinkSheet.vue` calls `joinOpenAsync` and hands the open vault to `src/pages/index.vue`, which opens the workspace as after unlocking. If opening fails: a toast, the sheet closes and `OnboardingUnlockSheet` opens for the vault (needs T006).
- [x] T008 [US5] Cover the window in `scripts/check-link-sheet.ts`, part of `check:settings`: no field before a choice; a scan leads to the form with the focus on the passphrase; the passphrase leaves the fields once the link has started; `done` opens once; a failed opening leads to the unlock sheet; empty device name and taken vault name show under their fields.
- [x] T009 [US5] Follow the new steps in `scripts/e2e/lib/sync-ui.ts` (`submitLinkForm`, `openLinkedVault` waits for the workspace only) and in the scenarios `link-qr`, `link-sheet-servers`, `sync-link`, `sync-link-pause` and `sync-link-restart` under `scripts/e2e/scenarios/`; waiting for the state `done` goes, because the sheet closes. Run `sync-link` and `link-qr` locally.

**Checkpoint**: whoever has a vault elsewhere is inside it after a scan and a passphrase.

---

## Phase 3: Foundational - one module for all permissions (PR A)

**Purpose**: stories 2, 3 and 4 need it. Needs #1591 on `main`.

- [x] T010 In `plugin/`: aliases `notifications` (`POST_NOTIFICATIONS`) and `camera` (`CAMERA`) and `permissionKnown` instead of `localNetworkRequired` in `HaexAndroidPlugin.kt`; `Permission` in `plugin/src/lib.rs` with `Notifications` and `Camera`; the callers in `plugin/src/android.rs` and `other.rs`.
- [x] T011 Turn `rs/local_network.rs` into `rs/system_permissions/` with the states "granted, undecided, refused, denied, unknown" and the three commands of `contracts/tauri-commands.md` (needs T010). Move its callers: `rs/app_setup.rs`, `rs/sync/link/path_watch.rs`, `rs/command_list.rs`. A permission whose state cannot be read is listed as `unknown` and the reason is logged. Tests in files of their own: the mapping of every state, an unknown permission is not listed, one failure does not hide the others.
- [x] T012 `src/composables/useLocalNetwork.ts` and `src/components/connection/ConnectionInfo.vue` use the new commands; `ensureAskedAsync` asks only for `undecided`. `camera_scan_begin` in `rs/camera_gate.rs`, which asks for the camera on Android, asks in turn like `system_permission_request` (needs T011). Adapt `scripts/check-connection-info.ts`.
- [x] T033 `restoreAsync` in `src/stores/assistant.ts` only checks the state of the microphone: it switches the assistant on when the permission is granted or not listed by `system_permissions_list`, and else leaves it off and keeps `assistant.enabled` (needs T011; research R3, FR-012). No question and no toast. The rule goes into `restoreWanted` in `src/lib/assistant/indicator.ts`, with cases in `scripts/check-assistant-restore.ts`: granted, not listed, `undecided`, `refused`, `denied`, `unknown`. A tap on the toggle asks as before.

**Checkpoint**: linking, scanning, the voice assistant and the connection info behave as before, except that HaexVault no longer raises a question by itself for a permission that was answered, and opening a vault never raises the microphone's.

---

## Phase 4: User Story 3 - Permissions can be looked up and changed later (P2, PR B)

**Goal**: the list of permissions as a page of the settings. Before story 2, which shows the same list.

**Independent test**: quickstart, phone steps 3 and 4.

- [ ] T013 [P] [US3] `src/lib/permissions/registry.ts`: group, icon and text keys of the six permissions in the order of the spec's table, and the sorting into groups with a feature's permissions on top. Tests in `scripts/check-permissions.ts` with the script `check:permissions`.
- [ ] T014 [P] [US3] `src/composables/useAppReturn.ts`, drawn out of `useFilesAllAccess`, `useLinkResumeOnReturn`, `src/components/connection/ConnectionInfo.vue` and `src/pages/index.vue`, which use it afterwards.
- [ ] T015 [US3] `src/composables/usePermissions.ts`: read on opening and on return, ask, open the system's settings, "allow recommended" as a loop over `undecided` and `refused` (needs T013, T014). A state that cannot be read is one toast.
- [ ] T016 [US3] `src/components/permissions/List.vue` with its line in `DESIGN.md`, as in `contracts/ui.md` (needs T015).
- [ ] T017 [US3] `requires` in `src/lib/settings/registry.ts` and `search.ts`; `src/components/settings/PermissionsView.vue` at `/general/permissions` and `/general/permissions/for/:feature`; the callers `OverviewView.vue` and `src/components/apps/SettingsApp.vue` (needs T016). Extend `scripts/check-settings.ts`, `check-settings-overview.ts`, `check-provider-search.ts` and `check-local-data-texts.ts`: no row and no hit on a desktop.
- [ ] T018 [US3] Scenario `scripts/e2e/scenarios/android-permissions.test.ts` on the emulator: the list, a grant and `pm revoke`, which ends the app, so it starts again.

---

## Phase 5: User Story 1 - From the first start into the vault (P1, PRs C and D)

**Goal**: the pages from the welcome to the open vault.

**Independent test**: quickstart, desktop steps 1 to 6.

### PR C: the page frame and the names

- [ ] T019 [P] [US1] `onboardingPages` in `src/lib/onboarding/pages.ts`, by the table in `data-model.md`, with tests in `scripts/check-onboarding-pages.ts`, part of `check:onboarding`: among them, the list made at vault open keeps `contact` after the name was saved or skipped.
- [ ] T020 [US1] `src/components/onboarding/Page.vue` with its line in `DESIGN.md`, as in `contracts/ui.md`: progress, back, one main button, at most one quiet second way, always reachable.
- [ ] T021 [US1] `src/components/onboarding/FirstOpenPages.vue` over `src/pages/workspace/[instance].vue`, `inert` below, in place of `FirstOpenSheet.vue`, which goes (needs T019, T020). The list of pages is made once, when the names were read, and not from the current `steps` of `useFirstOpen`, which drop a saved name (research R8). The `done` event of #1591 for the local network stays. Adapt `scripts/check-first-open.ts` and `answerFirstOpen` in `scripts/e2e/lib/flows.ts`.

### PR D: the onboarding

- [ ] T022 [P] [US1] `onboarding_due` and `onboarding_leave` in `rs/instances/onboarding.rs`, the marker `onboarding-done` in `rs/local_data/folders.rs`. Tests: each row of the table in `data-model.md`; a mark that cannot be written changes no answer.
- [ ] T023 [P] [US1] `show` in `src/composables/useColorScheme.ts`; `loadAsync` stores a scheme chosen before the vault was open when the vault has none. Extend `scripts/check-appearance.ts`.
- [ ] T024 [P] [US1] `src/composables/useVaultOpening.ts`, drawn out of `src/pages/index.vue`, and `src/components/onboarding/CreateForm.vue`, drawn out of `CreateSheet.vue`. Adapt `scripts/check-vault-passphrase-lifetime.ts`.
- [ ] T025 [US1] `src/composables/useOnboarding.ts`, which keeps the list of pages made at vault open, and `src/pages/onboarding.vue` with the pages welcome and vault; `src/pages/index.vue` goes there when `onboarding_due` says so (needs T019 to T024). The quiet way to the start page calls `onboarding_leave`.
- [ ] T026 [US1] The finish page in `FirstOpenPages.vue`, with "KI einrichten" as the second way to `/ai` (needs T025).
- [ ] T027 [US1] Back: `leaveApp` in `plugin/` and `platform_leave_app` in `rs/platform/commands.rs`; `src/plugins/actions.client.ts` asks the onboarding first (needs T025).
- [ ] T028 [US1] `openStartPage` in `scripts/e2e/lib/flows.ts` for every scenario that uses the start page, and the scenario `scripts/e2e/scenarios/onboarding-first-start.test.ts` (needs T026).

---

## Phase 6: User Story 2 - All permissions on one page, with their reasons (P1, PR D)

**Goal**: the permissions as the second page on Android.

**Independent test**: quickstart, phone steps 1 and 2.

- [ ] T029 [US2] The page `permissions` in `src/pages/onboarding.vue` with `PermissionsList` and the main button "Empfohlene erlauben", which becomes "Weiter" (needs T016, T025). Extend `android-permissions.test.ts`: refusing one does not stop the rest, and no page shows on a desktop.

---

## Phase 7: User Story 4 - A setting says when its permission is missing (P3, PR E)

**Goal**: a hint above a setting that is on and cannot work.

**Independent test**: quickstart, phone step 5.

- [ ] T030 [P] [US4] Blocked until the spec's open question on the scope of a dismissal is answered. The five features of research R10 in `src/lib/permissions/registry.ts`, and when a hint shows: "a permission is missing that is not in" `permissions.hint.<feature>`; `voiceAssistant` counts as on by `assistant.enabled`, not by the running state (research R10); a value that cannot be read counts as not dismissed. Extend `scripts/check-permissions.ts`.
- [ ] T031 [US4] `src/components/permissions/Hint.vue` with its line in `DESIGN.md`, above the five settings named in the plan (needs T030).

---

## Phase 8: Polish

- [ ] T032 Go through `quickstart.md` by hand on a desktop and on a phone with Android 17, and set the status of `spec.md`.

---

## Dependencies

- F needs nothing. A needs #1591. B needs A. C needs nothing. D needs B and C. E needs B.
- Inside a phase the tasks go in order, except where marked [P].

**In parallel**: T001 and T003 with T005; T013 with T014; T019 with T022, T023 and T024. PR C can be built beside A and B.

## Strategy

Story 5 ships first and is useful alone. Then the permissions (A, B), beside them the page frame (C), then the onboarding
itself (D) and the hints (E). Until D lands a new installation shows the start page as today.
