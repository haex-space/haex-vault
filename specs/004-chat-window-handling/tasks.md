---
description: 'Actionable, dependency-ordered task list for chat window and session handling'
---

# Tasks: Chatfenster und Session-Handling

**Input**: Design documents from `specs/004-chat-window-handling/`
**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/tauri-commands.md, quickstart.md
**Tests**: Backend regression tests are required for load lifecycle and race conditions; frontend verification follows the repository's existing manual quickstart convention.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel when files and dependencies do not overlap
- **[Story]**: User story label, required for story-phase tasks
- Every task names the concrete file or files it changes.

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Establish the shared frontend contract and feature-local UI surface.

- [x] T001 [P] Add `ModelLoadStatusPayload`, `ModelLoadErrorEvent`, and related load-phase types to `src/composables/useChat.ts` according to `specs/004-chat-window-handling/contracts/tauri-commands.md`.
- [x] T002 [P] Add the new composer, model-load, and reasoning i18n keys to `src/i18n/locales/de.json` and `src/i18n/locales/en.json` with identical key trees.
- [x] T003 [P] Create the feature-local component files `src/components/chat/ReasoningAccordion.vue`, `src/components/chat/ComposerControl.vue`, and `src/components/chat/ComposerSettingsPopover.vue` with typed props/events and no hardcoded user-facing strings.

**Checkpoint**: Shared types, locale keys, and component boundaries exist; no runtime behavior has changed.

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Make model preloading observable, cancellable, and safe across Vault/model races.

**⚠️ CRITICAL**: No user story implementation may begin until this phase is complete.

- [x] T004 Add ephemeral `ModelLoadStatus`, a monotonically increasing `vault_generation`, a monotonically increasing `load_id`, and a cancellable preload handle to `src-tauri/src/chat/session.rs`; keep all new state outside SQLite.
- [x] T005 Refactor `src-tauri/src/chat/commands.rs` so manual `load_model` and the internal preload share one model-load implementation, publish `model-load-progress` with `vaultGeneration` and `loadId`, and publish structured `model-load-error` on failure.
- [x] T006 Add the read-only `model_load_status` Tauri command to `src-tauri/src/chat/commands.rs` and register it in `src-tauri/src/lib.rs`.
- [x] T007 Add `modelLoadStatusAsync`, `onModelLoadProgress`, `onModelLoadStatus`, and `onModelLoadError` wrappers to `src/composables/useChat.ts`; ignore events and snapshots whose `vaultGeneration` does not match the active Vault, and stale events by `loadId` within the same generation.
- [x] T008 Implement `start_default_model_preload` and `cancel_preload_and_wait` in `src-tauri/src/chat/commands.rs` or the shared chat runtime module, walking the Spec 002 resolver's fallback order restricted to local candidates (skip a preference tier that resolves to a provider model instead of falling back to it) per `specs/004-chat-window-handling/contracts/tauri-commands.md`, and ensuring a preload does not hold `ChatState.operation` long enough to block Vault switching.
- [x] T009 Wire the preload start after active-instance publication in `src-tauri/src/instances/create.rs` and `src-tauri/src/instances/open.rs`; in `open.rs`'s Vault-switch path, call and await `cancel_preload_and_wait` on any preload of the previous Vault, then bump `vaultGeneration`, before publishing the new Vault.
- [x] T010 Cancel and await any running preload before close or manual model replacement in `src-tauri/src/instances/close.rs` and `src-tauri/src/chat/commands.rs`.
- [x] T011 [P] Add unit coverage for `vault_generation` and `load_id` monotonicity, stale-result rejection across a Vault switch, and status transitions in `src-tauri/src/chat/session_tests.rs`; register the test module in `src-tauri/src/chat/mod.rs`.
- [ ] T012 _(entfallen: kein Preload beim Vault-Open mehr, spec.md)_ Add lifecycle integration coverage in `src-tauri/tests/chat_model_preload.rs` for preload after Vault publication, no duplicate load when the Chat mounts, cancellation during a Vault switch, and a stale-`vaultGeneration` event from a cancelled preload not overwriting the new Vault's status.

**Checkpoint**: A background preload can run, be observed by a later-mounted page, and be cancelled without publishing stale state or blocking Vault lifecycle operations.

---

## Phase 3: User Story 1 - Jeder Chat-Einstieg beginnt mit einer neuen Unterhaltung (Priority: P1) 🎯 MVP

**Goal**: Every entry into the Chat starts with a clean transient conversation while preserving explicit access to history.

**Independent Test**: Send a message, leave and reopen Chat, verify that no prior thread is selected, send again, and verify the second message belongs to a new thread while the first remains in history.

### Implementation for User Story 1

- [x] T013 [US1] Change `refreshThreads` in `src/pages/chat/[instance].vue` so loading the thread list never automatically selects the first persisted thread.
- [x] T014 [US1] Initialize a transient new-chat draft in `src/pages/chat/[instance].vue` on every Chat entry and reset `activeThreadId`, input, pending stream state, and `expandedReasoning` for the draft.
- [x] T015 [US1] Preserve explicit history selection in `src/pages/chat/[instance].vue`, including message loading, pending approval routing, and returning to the transient draft through the existing New Chat action.
- [x] T016 [US1] Ensure the send path in `src/pages/chat/[instance].vue` sends `threadId: null` for the draft and refreshes history only after the backend returns the newly created thread.
- [x] T017 [US1] Add a backend regression test in `src-tauri/tests/chat_message_idempotency.rs` or a new `src-tauri/tests/chat_new_thread.rs` proving that `threadId: null` creates a new thread and never appends to the most recent thread.
- [ ] T018 [US1] Document and execute the new-entry and abandoned-draft scenarios in `specs/004-chat-window-handling/quickstart.md` without leaving empty persisted threads.

**Checkpoint**: Opening Chat always presents a new conversation; explicit history navigation and existing message persistence still work.

---

## Phase 4: User Story 2 - Das Modell wird bereits beim Vault-Open vorbereitet (Priority: P1)

**Goal**: The selected local default model is already loading or ready when the user opens Chat; provider models are not proactively connected.

**Independent Test**: Open a Vault with a local model, stay in Workspace, then open Chat and verify that the same preload is reused without a second model load.

### Implementation for User Story 2

- [x] T019 [US2] Update `src/pages/workspace/[instance].vue` to subscribe to and display a subtle localized preload status without making Workspace navigation dependent on model readiness.
- [x] T020 [US2] Replace Chat-page-only model resolution in `src/pages/chat/[instance].vue` with listener registration plus `modelLoadStatusAsync`; reuse the global ready session and show loading/error states until the current status is settled.
- [x] T021 [US2] Guard manual model selection in `src/pages/chat/[instance].vue` so selecting another model invalidates the current preload and cannot be overwritten by a stale completion.
- [x] T022 [US2] Add structured preload error localization and retry/model-selection affordances in `src/pages/chat/[instance].vue` and `src/i18n/locales/de.json`.
- [ ] T023 _(entfallen: kein Preload beim Vault-Open mehr, spec.md)_ [US2] Add test coverage in `src-tauri/tests/chat_model_preload.rs` for no candidate, a provider-only candidate (preload stays `idle`, no proactive connection), local model ready, preload failure, and a second Vault replacing the first Vault's load.
- [ ] T024 _(entfallen: kein Preload beim Vault-Open mehr, spec.md)_ [US2] Execute the Vault-open and model-preload scenarios in `specs/004-chat-window-handling/quickstart.md` on the normal build and a local-model build.

**Checkpoint**: Model startup begins at Vault-open, is visible to Workspace/Chat, and remains correct across failures and Vault switches.

---

## Phase 5: User Story 3 - Kompakte Chat-Konfiguration direkt im Composer (Priority: P1)

**Goal**: Model, Effort, and Permission controls are compact, accessible, and integrated into one Composer; Reasoning is automatic when supported by the selected model.

**Independent Test**: Inspect the Composer on desktop and narrow widths; open each control, change a value, and verify keyboard and screenreader access.

### Implementation for User Story 3

- [x] T025 [P] [US3] Implement the single Model/Effort settings trigger and popover in `src/components/chat/ComposerSettingsPopover.vue`, including current-value display, focus handling, and accessible naming.
- [x] T026 [US3] Move the model picker and Effort control into the single settings popover in `src/pages/chat/[instance].vue` without changing model-selection semantics.
- [x] T027 [US3] Remove the Reasoning mode control/state from `src/pages/chat/[instance].vue` and keep Reasoning automatic for models that support it; preserve the existing Effort control values and disabled states.
- [x] T028 [US3] Integrate `PermissionPrompt` into the compact Composer control area in `src/pages/chat/[instance].vue` without changing Spec 003 approval behavior.
- [x] T029 [US3] Keep the Settings-Button, separate Permission-Dropdown, and send/cancel action in one responsive row below the textarea; make the Settings-Popover visible above the row, immune to composer overflow clipping, and adapt to narrow viewports while preserving keyboard focus styles.
- [x] T030 [US3] Verify all new Composer labels and option text in `src/i18n/locales/de.json` and `src/i18n/locales/en.json`, excluding a Reasoning-mode label and including accessible labels and current-value announcements.
- [ ] T031 [US3] Execute the Composer desktop, narrow-viewport, keyboard, and unchanged-value scenarios in `specs/004-chat-window-handling/quickstart.md`.

**Checkpoint**: Composer configuration is compact and integrated; model, Effort, and Permission semantics remain unchanged, and supported models use Reasoning automatically.

---

## Phase 6: User Story 4 - Das Eingabefeld wächst mit mehrzeiligem Text (Priority: P1)

**Goal**: The prompt textarea grows with its content up to a bounded maximum and then scrolls internally.

**Independent Test**: Enter one line, several lines, and a long prompt; verify growth, bounded height, internal scrolling, send behavior, and reset.

### Implementation for User Story 4

- [x] T032 [P] [US4] Create `src/composables/useAutoResizeTextarea.ts` with a typed resize handler that resets height, reads `scrollHeight`, clamps to min/max height, and exposes the overflow state.
- [x] T033 [US4] Replace fixed `rows="3"` sizing and `resize-none` behavior in `src/pages/chat/[instance].vue` with `useAutoResizeTextarea`, a one-line minimum, and the planned bounded maximum height.
- [x] T034 [US4] Preserve `Enter` to send and `Shift+Enter` for newline in `src/pages/chat/[instance].vue`, including disabled/loading/streaming states and focus retention after resize.
- [x] T035 [US4] Reset the textarea height after successful send and after starting a new Chat draft in `src/pages/chat/[instance].vue`.
- [ ] T036 [US4] Execute the multiline, maximum-height, internal-scroll, send-reset, and narrow-viewport scenarios in `specs/004-chat-window-handling/quickstart.md`.

**Checkpoint**: Long prompts remain readable and fully editable without making the Composer or viewport unusable.

---

## Phase 7: User Story 5 - Reasoning ist nachvollziehbar, aber standardmäßig verborgen (Priority: P1)

**Goal**: Non-empty Reasoning is visible per Assistant response through an independently controllable, collapsed accordion.

**Independent Test**: Generate two responses with Reasoning, verify both accordions start closed, open only one, and verify live updates and unchanged normal answer text.

### Implementation for User Story 5

- [x] T037 [US5] Implement native disclosure semantics in `src/components/chat/ReasoningAccordion.vue` with `aria-expanded`, keyboard operation, localized label, and a bounded scrollable content region.
- [x] T038 [US5] Integrate `ReasoningAccordion` into `src/pages/chat/[instance].vue` for non-empty reasoning only; keep the normal Assistant answer fully visible when collapsed.
- [x] T039 [US5] Remove the old `auto`/`on`/`off` display branching in `src/pages/chat/[instance].vue`; render the accordion solely when non-empty Reasoning deltas exist and never auto-expand it.
- [x] T040 [US5] Preserve live `TokenEvent.reasoning` updates while an accordion is open and clear per-message expansion state on new Chat entry/reload in `src/pages/chat/[instance].vue`.
- [x] T041 [US5] Confirm that `src/composables/useChat.ts` and `src/pages/chat/[instance].vue` do not add Reasoning persistence to `chat_messages` or alter Spec 003 stream/retry behavior.
- [x] T042 [US5] Add the `reasoning_requested` capability field to `ChatRequest` in `src-tauri/src/adapters/types.rs`, resolve it from the selected model in `src-tauri/src/chat/commands.rs`, and add regression tests in `src-tauri/src/adapters/anthropic_tests.rs` (and the local adapter's tests) covering a reasoning-capable model, a non-capable model, and the resulting presence/absence of `StreamChunk::Delta.reasoning`.
- [ ] T043 [US5] Execute the Reasoning accordion, independent expansion, streaming update, keyboard, and reload scenarios in `specs/004-chat-window-handling/quickstart.md`.

**Checkpoint**: Every available Reasoning block is discoverable but collapsed by default, independently expandable, and non-invasive to the main response.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Validate the complete feature and reconcile the owning documentation.

- [x] T044 [P] Update `specs/002-onboarding-model-prefs/spec.md` with an explicit cross-reference that Spec 004 supersedes its chat-entry, Composer, and Reasoning-visibility assumptions while preserving its model fallback contract.
- [x] T045 [P] Run an automated `de`/`en` locale-key parity check against all new keys referenced by `src/pages/chat/[instance].vue`, `src/components/chat/ComposerSettingsPopover.vue`, `src/components/chat/ComposerControl.vue`, `src/components/chat/ReasoningAccordion.vue`, and `src/pages/workspace/[instance].vue`.
- [x] T046 Run `cargo test --lib` and the focused preload/new-thread integration suites from `src-tauri/tests/`.
- [x] T047 Run `pnpm typecheck` and fix any binding/type regressions in `src/composables/useChat.ts` and the Chat pages.
- [ ] T048 Execute the complete `specs/004-chat-window-handling/quickstart.md` on desktop and a narrow viewport; record any deviations in the checklist at `specs/004-chat-window-handling/checklists/requirements.md`.
- [x] T049 Update `specs/004-chat-window-handling/checklists/requirements.md` with the completed validation state and any explicitly deferred findings.

---

## Dependencies & Execution Order

### Phase Dependencies

- Setup (Phase 1) has no implementation dependency and can run immediately.
- Foundational (Phase 2) depends on Setup and blocks all user stories.
- US1 depends on the shared frontend types and can begin after the foundation.
- US2 depends on the foundation and is independent of the UI-only portions of US1, but both touch `src/pages/chat/[instance].vue` and should be merged sequentially there.
- US3, US4, and US5 depend on the shared Composer/page structure; execute sequentially when editing the same page, or split the page refactor into a coordinated change.
- Polish (Phase 8) depends on all selected stories.

### User Story Dependencies

- **US1**: Foundation only; no dependency on another user story.
- **US2**: Foundation only for backend preload; integrates with the Chat page from US1.
- **US3**: Foundation plus the existing Chat page; independent behaviorally, but shares the Composer file with US1/US2.
- **US4**: Composer structure from US3.
- **US5**: Message rendering from US1 and Composer/page state from US3; Reasoning event transport already exists in the foundation.

### Parallel Opportunities

- T001, T002, and T003 can run in parallel.
- T011 can run in parallel with T005-T010 after the runtime types are agreed.
- T025, T032, and T037 can be prepared in parallel because they use separate component/composable files; their page integrations must be sequenced.
- T044 and T045 can run in parallel with each other after implementation.

## Parallel Example: Shared Foundation

```text
Task: T001 Add load-status types in src/composables/useChat.ts
Task: T002 Add de/en i18n keys in src/i18n/locales/de.json and src/i18n/locales/en.json
Task: T003 Create chat component boundaries in src/components/chat/
```

## Parallel Example: UI Components

```text
Task: T025 Implement ComposerSettingsPopover.vue
Task: T032 Create useAutoResizeTextarea.ts
Task: T037 Implement ReasoningAccordion.vue
```

## Implementation Strategy

### MVP First

1. Complete Setup and Foundation.
2. Complete US1 so every Chat entry starts cleanly and history remains usable.
3. Complete US2 so local model startup begins with Vault-open.
4. Validate US1 + US2 independently before the visual Composer work.

### Incremental Delivery

1. Add US3 for the integrated Composer controls.
2. Add US4 for textarea auto-growth.
3. Add US5 for collapsed Reasoning visibility.
4. Run the full Polish phase and update the requirements checklist.

### Notes

- `[P]` is used only where tasks target distinct files or independent setup work.
- The existing repository has no frontend test runner; frontend acceptance is therefore documented manual verification, while backend lifecycle/race behavior receives Rust tests.
- No task changes the spaex or Spec Kit instruction layers.
