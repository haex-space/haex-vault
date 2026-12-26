# Implementation Plan: First-start onboarding and permissions page

**Branch**: `docs/127-onboarding-plan` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/127-first-start-onboarding/spec.md`

## Summary

A new route `/onboarding` holds the pages before a vault exists: welcome, permissions, vault. After that the workspace
shows the pages for the names and the finish page over itself, in the place of the drawer of spec 104. Both parts use one
page frame and one pure function that says which pages this person gets, so the progress indicator goes on across them.

Linking this device from the start page becomes three steps: scan, passphrase, transfer. When the transfer is finished the
backend opens the vault with the passphrase it was given at the start.

All system permissions go through one Rust module, which is drawn out of the local network code of spec 106. One list in
the window gives each permission its group, texts and features; the onboarding, the settings page and the hints read it.

The decisions are in [research.md](research.md) (R1 to R15).

## Technical Context

**Language/Version**: Rust (the repository's toolchain); Kotlin (the plugin `haex-android`); TypeScript and Vue 3 (Nuxt).

**Primary Dependencies**: what the repository has: Tauri 2, `ts-rs`, `haex-ui`, `@vueuse/core`. **No new dependency.**

**Storage**: one empty marker file beside the vaults (R1) and one device-scoped preference per dismissed hint (R10; its
scope is an open question of the spec). No migration. See [data-model.md](data-model.md).

**Testing**: targeted `cargo test`, `node --test scripts/check-*.ts`, end-to-end scenarios on the desktop and on the
Android emulator (API 35), and a phone with Android 17 for the local network.

**Target Platform**: Linux, Windows, macOS, Android. The permissions page, its settings entry and the hints exist where
the system has such permissions, which today is Android.

**Project Type**: desktop and mobile app (Tauri 2 + Nuxt).

**Performance Goals**: the start page appears as fast as today on a device with a vault; the check for the onboarding
looks only at file names.

**Constraints**: a second permission request replaces an open one in Tauri, so requests run one at a time.

**Scale/Scope**: 6 pages, 6 permissions, 5 features with a hint.

**Prerequisite**: pull request #1591 (local network permission, spec 106 stage C2) is on `main`.

## Constitution Check

_Gate from `.specify/memory/constitution.md` and `.spaex/constitution.md`; checked before the research and again after
the design, with the same result._

| Principle                                | Status                                                                                                             |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| No secrets in git, no local paths        | Pass. All paths in the documents are repository-relative.                                                          |
| Pinned revisions, opt-in sources         | Not touched.                                                                                                       |
| Relay unavailability never blocks work   | Pass. No page needs the network.                                                                                   |
| Existing code first (graphify, ponytail) | Pass. See Reuse; one permission module replaces the one for the local network.                                     |
| Files under 500 lines                    | Pass. `HaexAndroidPlugin.kt` (444) gets two short commands; `LinkSheet.vue` (401) and `index.vue` (268) lose code. |
| UI feedback                              | Pass. Errors are toasts; a permission shows by its row; no save buttons outside the forms.                         |
| DESIGN.md building blocks                | Pass. See UI Building Blocks; `DESIGN.md` changes in the same pull request as the component.                       |
| Tests in files of their own              | Pass.                                                                                                              |

## Reuse

**Reused as it is**

- `firstOpenSteps` and its rules on when a name is asked: `src/lib/onboarding/firstOpen.ts`; `useFirstOpen`:
  `src/composables/useFirstOpen.ts`
- `useInstance().createAsync` and `importAsync`: `src/composables/useInstance.ts`
- `useLanguage().showAsync` and `loadAsync`: `src/composables/useLanguage.ts`
- `openAppSettings`, `allFilesAccess`, `requestAllFilesAccess` of the plugin:
  `src-tauri/plugins/haex-android/src/android.rs`
- `hostname::suggested_alias`: the suggested name of this device, used by `src-tauri/src/device/commands.rs`
- `usePreferences` with the device scope: `src/composables/usePreferences.ts`
- `useLinkFormText`, `useLinkJoinState`, `withLinkText` and `OnboardingLinkScanner` for reading a code and following a link:
  `src/composables/`, `src/lib/sync/linkForm.ts`, `src/components/onboarding/LinkScanner.vue`
- `Passphrase`, which erases itself: `src-tauri/src/instances/passphrase.rs`
- `ask_in_turn` of the plugin, which lets one question through at a time: `src-tauri/plugins/haex-android/src/asking.rs`. It
  comes with #1591 and is used by `HaexAndroid::request_permission` and by `SystemNotifier::allowed` (R5).

**Extended**

- `src-tauri/src/local_network.rs` becomes the module `src-tauri/src/system_permissions/`, for all six permissions. Its
  enum `LocalNetwork` becomes `PermissionState` with the new state `refused` (R3); its three commands become
  `system_permissions_list`, `system_permission_request` and `system_permissions_open_settings`. Callers:
  `src/composables/useLocalNetwork.ts`, `src/components/connection/ConnectionInfo.vue`, `app_setup.rs`,
  `sync/link/path_watch.rs`.
- `Permission` of the plugin gains `Notifications` and `Camera`: `src-tauri/plugins/haex-android/src/lib.rs`, with their
  aliases in `HaexAndroidPlugin.kt`. `localNetworkRequired` becomes `permissionKnown`, which answers for any permission.
- `ensureCameraAsync` in `src/composables/useQrScan.ts` asks through `system_permission_request` on Android, so that the
  scanner waits its turn like every other question (R5). Elsewhere it keeps the scanner plugin's own request.
- `LinkJoin` keeps the passphrase of the running link (R14): `src-tauri/src/sync/link/join_task.rs`. `LinkVault::create` and
  `reopen` take it shared instead of owned: `src-tauri/src/instances/link_vault.rs`. Callers: `start` and
  `resume_after_restart`, and their tests.
- `open_instance` gives its body to a function that `link_join_open` calls too: `src-tauri/src/instances/open.rs`
- `useLinkJoinState` no longer shows a toast for a finished link: `src/composables/useLinkJoinState.ts`
- `submitLinkForm` goes through the new steps, and `openLinkedVault` only waits for the workspace: `scripts/e2e/lib/sync-ui.ts`.
  Callers: `link-pause.ts` and the scenarios `sync-link`, `sync-link-pause`, `sync-link-restart`, `link-qr` and
  `link-sheet-servers`.
- `useLocalNetwork().ensureAskedAsync` asks only while the state is `undecided`, so not after a first refusal (R3).
- The restore of the voice assistant at vault open reads `system_permissions_list` and switches on only when the
  microphone is granted or not listed, so it never asks (R3): `src/stores/assistant.ts`, the rule in
  `src/lib/assistant/indicator.ts`.
- `useColorScheme` gains `show`, the counterpart of `useLanguage().showAsync`, and `loadAsync` stores a scheme chosen
  before the vault was open when the vault has none: `src/composables/useColorScheme.ts`. Callers: the start page and the
  workspace.
- `LocalFolder` gains the marker file, kind `installation`: `src-tauri/src/local_data/folders.rs`
- `SettingsLocation` gains `requires`, and `overviewRows`, `overviewGroups` and `searchSettings` the facts about this
  device: `src/lib/settings/registry.ts`, `search.ts`. Callers: `OverviewView.vue`,
  `src/components/apps/SettingsApp.vue` and the scripts `check-settings`, `check-settings-overview`, `check-provider-search`
  and `check-local-data-texts`.
- The handler of Android's back gesture asks the onboarding first: `src/plugins/actions.client.ts`
- `answerFirstOpen` answers the pages instead of the drawer, and a new `openStartPage` leaves the onboarding:
  `scripts/e2e/lib/flows.ts`. Callers: `createAndUnlock`, `sync-ui.ts`, and the scenarios `link-qr`, `link-sheet-servers`
  and `settings-language`.

**New**

- `onboardingPages`, `src/lib/onboarding/pages.ts`: which pages, in which order. `firstOpenSteps` was looked at: it answers
  only for the names, and is used inside.
- `useOnboarding`, `src/composables/useOnboarding.ts`: the current page and whether the onboarding runs, kept from
  `/onboarding` to the workspace. `useFirstOpen` reads the vault and cannot live before one is open.
- `onboarding_due` and `onboarding_leave`, `src-tauri/src/instances/onboarding.rs`. The installation id was looked at as
  the mark: it is written before a creation can still fail (R1).
- `src/lib/permissions/registry.ts`: group, icon, texts and features of each permission. Rust knows only the state,
  because texts belong to the locale files.
- `usePermissions`, `src/composables/usePermissions.ts`: the states, read on opening and on return. `useFilesAllAccess`,
  `useLinkResumeOnReturn`, `ConnectionInfo.vue` and `index.vue` listen for the return themselves; the listener is drawn out
  as `useAppReturn`, `src/composables/useAppReturn.ts`, and used by these four and the new one.
- `useVaultOpening`, `src/composables/useVaultOpening.ts`: opening a created or imported vault, drawn out of
  `src/pages/index.vue` and used by the start page and the onboarding.
- `device_suggested_name`, `src-tauri/src/device/commands.rs`: the name for the link form. `current_device_info` needs an
  open vault.
- `link_join_open`, `src-tauri/src/sync/commands/link.rs`: opens the vault of the finished link. `open_instance` was looked at:
  it needs the passphrase from the window, which no longer has it (R14).
- `leaveApp` in `HaexAndroidPlugin.kt`, with the command `platform_leave_app` in `src-tauri/src/platform/commands.rs`:
  puts HaexVault in the background. `end_process` was looked at: it ends the app, which back must not do.

## UI Building Blocks

**Reused as it is**

- `UiButton`, `UiInput`, `UiInputPassword`, `UiProgress`: `haex-ui/components/ui/`
- `SettingsGroup`, `SettingsRow`, `SettingsSelect`: `src/components/settings/`
- `OnboardingImportVaultSheet` for the passphrase of a chosen vault file: `src/components/onboarding/ImportVaultSheet.vue`
- `PermissionsLocalNetworkSheet` before the first link: `src/components/permissions/LocalNetworkSheet.vue`
- `SettingsNotOnThisDevice` for the permissions page opened by address on a desktop:
  `src/components/settings/NotOnThisDevice.vue`
- `toast` for every failure

**Extended**

- `OnboardingCreateSheet` (`src/components/onboarding/CreateSheet.vue`): its form moves to `OnboardingCreateForm`
  (`CreateForm.vue`), which the sheet and the vault page show.
- `OnboardingLinkSheet` (`src/components/onboarding/LinkSheet.vue`): shows the steps `start`, `form` and `progress` (R15). Its
  fields move to `OnboardingLinkForm`; the name of this device leaves the accordion, holds the suggested name and shows its
  error under the field. The button "Vault öffnen" goes.
- `ChatFlagSetting`, `SettingsFileDeviceAccessSetting`, `SettingsAssistantSetting`, `SettingsFederationView` and
  `ContactsSync` show the hint above themselves.

**New**

- `OnboardingPage`, `src/components/onboarding/Page.vue`: the frame of one page. `UiDrawerModal` was looked at: it lies over
  another view and has no progress or way back. Line for `DESIGN.md`, section 5: "Onboarding page: one topic per page on the
  first start and for the names; progress on top, title, one short text, content, the main button and at most one quiet
  second way always visible at the bottom; one column on every window".
- `OnboardingLinkStart`, `src/components/onboarding/LinkStart.vue`, and `OnboardingLinkForm`, `src/components/onboarding/LinkForm.vue`:
  two steps of the link sheet, drawn out of it. The quiet way to enter the data by hand is `UiButton` with the variant
  `link`, which the chat uses already.
- `OnboardingFirstOpenPages`, `src/components/onboarding/FirstOpenPages.vue`: the names and the finish page over the
  workspace. It replaces `OnboardingFirstOpenSheet`, which goes.
- `PermissionsList`, `src/components/permissions/List.vue`: the groups of permissions, built from `SettingsGroup` and
  `SettingsRow`. Line for `DESIGN.md`, section 4: "`PermissionsList`: the permissions of the system with reason, state as
  text and icon, and the button that asks or opens the system's settings; groups needed for a setting, recommended,
  optional, allowed".
- `PermissionsHint`, `src/components/permissions/Hint.vue`, a `SettingsGroup` with one row. `PermissionWarning` was looked
  at: it warns about what a permission reaches, with the role `alert`, and cannot be dismissed. Line for `DESIGN.md`,
  section 4: "`PermissionsHint`: directly above a setting that is on and lacks its permission; names it, leads to it, can
  be dismissed".

**Feedback**: an allowed permission moves to the group "Allowed", without a toast. A missing device name stands under its
field. A permission whose state cannot be read keeps its row, and a toast says so once.

## Project Structure

### Documentation (this feature)

```text
specs/127-first-start-onboarding/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── tauri-commands.md
│   └── ui.md
└── tasks.md             # written by /speckit-tasks
```

### Source Code (repository root)

```text
src-tauri/
├── plugins/haex-android/            # permissions, permissionKnown, leaveApp
└── src/
    ├── system_permissions/          # new, from local_network.rs: mod.rs, commands.rs and tests
    ├── instances/                   # onboarding.rs (new): due, leave; open.rs, link_vault.rs
    ├── sync/                        # link/join_task.rs, commands/link.rs
    ├── device/commands.rs
    ├── local_data/folders.rs
    ├── notifications/system.rs
    └── platform/commands.rs
src/
├── pages/                           # onboarding.vue (new); index.vue, workspace/[instance].vue
├── components/onboarding/           # Page, CreateForm, FirstOpenPages, LinkStart, LinkForm (new); CreateSheet, LinkSheet
├── components/permissions/          # List, Hint (new)
├── components/settings/             # PermissionsView (new); OverviewView and the settings with a hint
├── composables/                     # useOnboarding, usePermissions, useVaultOpening, useAppReturn (new)
└── lib/                             # onboarding/pages.ts, permissions/registry.ts (new); settings/registry.ts, search.ts
scripts/                             # check-onboarding-pages.ts, check-permissions.ts (new); check-first-open.ts
scripts/e2e/scenarios/               # onboarding-first-start, android-permissions (new)
```

**Structure Decision**: the feature extends the existing places for the start page, the settings and the Android plugin.
`system_permissions` is not called `permissions`, because `extensions/permissions` is about the rights of extensions.

## Delivery

| PR  | Content                                                                          | Stories |
| --- | -------------------------------------------------------------------------------- | ------- |
| A   | Rust and plugin: one module for all permissions; local network and camera use it | 2, 3    |
| B   | The list of permissions and its page in the settings                             | 3       |
| C   | The page frame; names as pages instead of the drawer                             | 1       |
| D   | The onboarding: marker, welcome, permissions, vault, finish, back gesture        | 1, 2    |
| E   | The hints above settings                                                         | 4       |
| F   | Linking this device: scan first, the form after it, straight into the vault      | 5       |

A needs #1591. B needs A. C needs none of them and can be built beside A and B. D needs B and C. E needs B. F needs none of
them and comes first, because it helps everyone who links a device today. Each pull request goes against `main` after the
ones it needs have landed, so none is stacked.

Until D lands, a new installation shows the start page as today; no intermediate state leaves a person without a way in.
