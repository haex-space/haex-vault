# Tasks: Readable Contact Names

**Input**: Design documents from `specs/125-contact-display/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, `quickstart.md`

## Phase 1: Foundational Name Resolution

**Purpose**: Provide one stable generated name pair for every vault identity and make it available to existing contact projections.

- [x] T001 [US1] Extend `name_for` in `src-tauri/src/contacts/share/name.rs` to derive a deterministic readable given-name and family-name pair from the vault public key when no user-provided name exists, while preserving supplied name parts.
- [x] T002 [US1] Update contact reads and headers in `src-tauri/src/contacts/store.rs` to expose generated name parts for legacy card-linked contacts with no user-provided name, without replacing supplied name values.

## Phase 2: User Story 1 - Recognize contacts without a saved name (Priority: P1)

**Goal**: Contacts with a vault address and no user name have readable, stable given and family names across contact views.

**Independent Test**: Resolve an unnamed address-bearing contact in the contact overview, editor, and another view; confirm the same readable pair appears after reopening and a user's name remains unchanged.

- [x] T003 [US1] Ensure the existing contact overview and editor in `src/components/contacts/EntryPage.vue` and `src/components/contacts/EntryEditor.vue` show and retain generated name parts from contact data.

## Phase 3: User Story 2 - See saved contact names in file sharing (Priority: P1)

**Goal**: File-browser and share views show the current contact name rather than an npub or stale grant label.

**Independent Test**: Open the file browser and share dialog for contacts with saved names, generated names, and older stored grant labels; confirm the current contact name is shown while the original vault identity is selected.

- [x] T004 [US2] Update the `FilesContactShares` name projection in `src-tauri/src/files/peer/contacts.rs` to use the current local contact name when available and the generated name otherwise.
- [x] T005 [US2] Update contact name resolution in `src/components/files/ShareDialog.vue` and `src/components/files/SharesList.vue` so current contact names take precedence over stored grant labels and npub fallbacks.

## Phase 4: User Story 3 - Start with a readable name for a new vault (Priority: P1)

**Goal**: A new vault keeps “Ich” as its own-contact label and starts with editable generated given and family names.

**Independent Test**: Create a vault; confirm the first-open form is prefilled with the generated pair, can be replaced with a real name, and the own contact still appears as “Ich”.

- [x] T006 [US3] Seed the own contact's generated name parts after vault identity creation in `src-tauri/src/instances/create.rs` while preserving the own contact id and “Ich” label.
- [x] T007 [US3] Update first-open state and form handling in `src/lib/onboarding/firstOpen.ts`, `src/composables/useFirstOpen.ts`, and `src/components/onboarding/FirstOpenSheet.vue` so generated defaults do not suppress onboarding and are prefilled for editing.

## Phase 5: User Story 4 - Give imported unnamed contacts a readable name (Priority: P1)

**Goal**: Importing an address-bearing contact without a user name stores and shows its generated given and family names.

**Independent Test**: Accept an unnamed contact share with a vault address, confirm its generated pair is in the contact overview and editor, then replace it with a user name.

- [x] T008 [US4] Update import planning and acceptance in `src-tauri/src/contacts/share/preview.rs` and `src-tauri/src/contacts/share/merge.rs` to initialize missing imported contact name parts from the vault key and avoid storing an npub fallback as a name.

## Phase 6: Align Existing Specifications

**Purpose**: Keep prior contact-sharing and first-open requirements consistent with the accepted behavior.

- [x] T009 Update the own-contact name fallback requirements in `specs/060-contact-sharing/spec.md` and generated-default onboarding behavior in `specs/104-first-open-onboarding/spec.md`.

## Phase 7: User Story 5 - Select and filter file shares by contact

**Goal**: Select multiple recipients in one share dialog and narrow the existing share overview by contact.

**Independent Test**: Select multiple contacts, confirm individual access levels remain editable, deselect one and save, then filter the overview by one or more recipients. With no recipients selected the share has no grants; with no filter selected the overview shows every share.

- [x] T010 Extend `SettingsMultiSelect` in `src/components/settings/MultiSelect.vue` to support an empty-selection mode of either all or none while retaining the existing default behavior.
- [x] T011 Replace the single-recipient input in `src/components/files/ShareDialog.vue` with one multi-recipient selector that preserves existing access levels, defaults new recipients to read, and allows an empty selection.
- [x] T012 Add a contact multi-filter to `src/components/files/SharesList.vue` and localized labels in `src/i18n/locales/de.json` and `src/i18n/locales/en.json`; an empty filter shows all shares.

## Dependencies & Execution Order

- T001 is the shared name-resolution foundation for T002–T008.
- T002 precedes the contact UI and file-browser projection work in T003–T005.
- T006 precedes T007 so onboarding can load the generated own-contact values.
- T008 uses the same generated name behavior from T001.
- T010 precedes T011 and T012 because both views share the empty-selection behavior.
- T011 and T012 can follow T010 independently.
- T009 aligns the existing documentation after the behavior paths are settled.
- No task can be performed in parallel safely because the Rust name-resolution contract is shared across all story paths.

## Implementation Strategy

Implement the shared deterministic name resolution first, then connect it to existing contacts and file shares. Seed and edit the own contact, handle imported contacts, and align prior specifications. Use `quickstart.md` for manual end-to-end scenarios.
