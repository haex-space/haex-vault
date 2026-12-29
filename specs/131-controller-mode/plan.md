# Implementation Plan: Controller mode, part 1 — dialogs and folder choice

**Branch**: `docs/131-controller-mode` | **Date**: 2026-12-29 | **Spec**: [spec.md](spec.md)

## Summary

haex-vault reads the controller in its own window while one of its dialogs of FR-009 is open, moves the focus, activates
and goes back. Extensions are kept from reacting by the frame shim. The system's folder dialog for extensions is replaced
by a haex-vault modal, asked for the way extension confirm dialogs are.

## Technical Context

**Language/Version**: Rust (Tauri 2), TypeScript / Vue 3 (Nuxt SPA)

**Primary Dependencies**: `haex-ui` layer (`UiDrawerModal`), `@vueuse/core`; no new dependency

**Storage**: one device-local table in the vault database

**Testing**: cargo tests, the repository's frontend unit tests for the pure modules, quickstart by hand with a controller

**Target Platform**: Linux, Windows, macOS; no change on phones

**Performance Goals**: polling only while a dialog is open; a folder of thousands of entries stays smooth (virtual list)

**Constraints**: extensions unchanged; grants as today

**Scale/Scope**: one new dialog, the existing prompts of FR-009, two pure modules, one composable

## Constitution Check

| Principle                                           | Result                                                                 |
| --------------------------------------------------- | ---------------------------------------------------------------------- |
| I No secrets                                        | none involved                                                          |
| II No local paths in config                         | none                                                                   |
| III Paths do not cross devices                      | remembered folder is `_no_sync`                                        |
| VI Instruction changes reviewed                     | `DESIGN.md` gains lines; a person reviews and merges that pull request |
| VII Local work without relay                        | unaffected                                                             |
| Workflow: topic branch and PR, Conventional Commits | followed                                                               |

Re-checked after design: no violation.

## Reuse

**Reused as it is**

- Protected-place check and grant of a chosen folder: `src-tauri/src/extensions/fs/dialogs/picking.rs:23`
- Waiting for the person's answer: `recv_answer`, `src-tauri/src/extensions/bridge/blocking.rs:120`
- Listing sources, folders and creating a folder: `files_sources`, `files_list`
  (`src-tauri/src/files/browser_commands/navigate.rs:70,149`), `files_create_folder` (`change.rs:22`), through `useFiles`
- Capability "folder choice exists": `platform::capabilities().folder_pick`

**Extended**

- `FileDialogs` / `DialogRequest` (`src-tauri/src/extensions/fs/dialogs.rs:46`): who asks; production `pick_folder` asks
  the window. Callers: `select_folder`, `save_files` (`dialogs.rs:370`),
  `TauriDialogs`, `FakeDialogs`
- Ending a frame's dialogs: `drop_dialogs_of` and `has_open_dialog` (`src-tauri/src/extensions/host.rs:411,432`) include
  folder requests
- Frame shim `SHIM` (`src-tauri/src/extensions/protocol/shim.rs:20`): wraps `getGamepads`; also used by `dev_init_script`
- Frame port messages (`src/composables/useExtensionFrame.ts`): sends `controller` over the shim channel and focuses its iframe when its folder request ends
- Device places and drives of the sync-rule picker (`src/components/files/FolderPicker.vue:72`): moved to
  `src/lib/files/devicePlaces.ts`, used by both
- Spec 112's table registry (`src-tauri/src/local_data/registry.rs`) and extension data removal: the new table

**New**

- Controller input as events (edges, repeat, locks): `src/lib/controller/pad.ts` — nothing in haex-vault reads gamepads
- Nearest control in a direction: `src/lib/controller/spatial.ts` — no spatial navigation exists
- Symbols of the hint bar by the pad's maker: `src/lib/controller/symbols.ts`
- Parent and index logic of the folder dialog: `src/lib/files/folderTrail.ts`
- Registration, polling, activation, mode: `src/composables/useControllerDialog.ts`
- Pending folder requests in the host: `src-tauri/src/extensions/fs/folder_requests.rs` — the confirm dialog's map
  (`host.rs:401`) answers yes or no only, and `host.rs` is large
- Window side of the requests: `src/composables/useFolderRequests.ts`
- Migration for the table, next free number, beside `src-tauri/src/identity/migrations_link_resume.rs`

## UI Building Blocks

**Reused as it is**

- `UiDrawerModal` (`haex-ui/components/ui/drawer/modal.vue`): the folder dialog and the existing prompts
- `SidebarRow`: folder rows, as in `FolderPicker.vue`
- `UiButton`, `UiButtonIcon`, `ShadcnSwitch` (hidden folders); toasts for action errors; shared loading and empty states

**Extended**

- None.

**New**

- Folder request dialog, `src/components/extensions/FolderRequestDialog.vue`: the app has a folder list only inside the
  sync-rule dialog, bound to a form field and to storages
- Controller hint bar, `src/components/controller/HintBar.vue`; `DESIGN.md` §4 gains its line
- Controller focus treatment: a rule in `src/assets/css/tailwind.css` for `[data-controller-mode] :focus`, ring token;
  `DESIGN.md` §6 gains: controller mode shows a thick focus ring and the hint bar, and ends with mouse or keyboard

**Feedback** (§6): a folder that cannot be read is explained inline with a way up; loading and empty use the shared
states; creating a folder keeps the confirm button disabled until the name is valid.

## Project Structure

Documents: `plan.md`, `research.md`, `data-model.md`, `quickstart.md`, `contracts/folder-request.md`,
`contracts/controller.md`.

Source: as named under Reuse and UI Building Blocks. Dialogs that register: `FolderRequestDialog`,
`extensions/{PermissionRequestDialog,PeerInvitationDialog,ModelReplacementDialog,FrameDialog,StorageDialog}`,
`agents/{RegistrationDialog,CallRequestDialog}`, `agentBrowser/PromptDialog`,
`browserBridge/{Approval,Presence,WriteAccess}Dialog`, `assistant/NoticeDialog`, `files/AgentPermissionDialog`,
`StorageCredentialsModal`, `extensions/EncryptedFolderChooser`, `files/ShareConfirmDialog`,
`files/SyncRuleConfirmDialog`, `contacts/ShareConfirmDialog`, `mail/LinkDialog`, `wm/CloseConfirm`.

**Structure Decision**: the existing layout; controller logic in `lib/controller` (pure, tested) and one composable.

## Order

1. Controller modules and composable, with one prompt (permission) as the proof
2. Shim and frame message
3. Folder request (host, table, window, dialog)
4. Remaining dialogs, hint bar, `DESIGN.md`
5. Quickstart with the real controller, including the soak test

## Follow-up outside this repository

haex-arcade's notice for "choose folder" by controller (haextension pull request 266) can be removed once this ships.

## Complexity Tracking

No violations.
