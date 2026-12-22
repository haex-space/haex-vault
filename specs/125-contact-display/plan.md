# Implementation Plan: Readable Contact Names

**Branch**: `feat/contact-display` | **Date**: 2026-12-21 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/125-contact-display/spec.md`

## Summary

Replace npub-based contact fallbacks with a stable, readable given-name and family-name pair derived from the vault public key. Extend the existing Rust contact-card resolver, seed the pair for the own contact and imported address-bearing contacts when no user name is present, and show current saved contact names in file-browser sharing surfaces. Keep “Ich” as the own contact's fixed label and preserve user-entered names.

## Reuse

### Reused as it is

- `Head`'s existing `given_name` and `family_name` fields in `src-tauri/src/contacts/model.rs`; no new stored fields are needed.
- `src/components/contacts/EntryEditor.vue` and `src/lib/contacts/draft.ts` for editing the contact name parts.
- `src/components/onboarding/FirstOpenSheet.vue` and `src/lib/onboarding/firstOpen.ts` for the existing first-open contact-name flow.
- The existing signed-card import preview and accept flow in `src-tauri/src/contacts/share/preview.rs` and `src-tauri/src/contacts/share/merge.rs`.
- Existing file-browser and share UI in `src/components/files/Sidebar.vue`, `src/components/files/ShareDialog.vue`, and `src/components/files/SharesList.vue`.

### Extended

- `name_for` in `src-tauri/src/contacts/share/name.rs:18`: generate the readable pair from the vault key when name parts are absent and return those parts with the resolved name. Existing callers in `build.rs` and import handling reuse the same result.
- `contacts::share::preview::plan` and `contacts::share::merge::accept` in `src-tauri/src/contacts/share/preview.rs` and `src-tauri/src/contacts/share/merge.rs`: initialize missing imported contact name parts from the vault identity without replacing supplied names.
- Own-contact initialization in `src-tauri/src/instances/create.rs` and the existing first-open flow: seed the readable pair while retaining “Ich” as the fixed own-contact label, distinguish generated defaults from a user-entered name when deciding whether first-open onboarding is due, and present the pair as editable defaults.
- `FilesContactShares` projection in `src-tauri/src/files/peer/contacts.rs` and the existing `contactName` resolver in `src/components/files/ShareDialog.vue:49`: resolve the current local contact name first and use the generated pair when no user name is stored; retain the vault key for identity and selection.
- Existing contact projections in `src-tauri/src/contacts/store.rs`: expose generated name parts for legacy address-bearing contacts that have no user-provided name, without overwriting existing user values.
- Existing `SettingsMultiSelect` in `src/components/settings/MultiSelect.vue`: add an explicit empty-selection mode so share recipients can use “none” while overview filters retain “all”.

### New

- None. The deterministic pair generation is folded into the existing `name_for` resolver after graph consultation found it as the matching name-resolution artifact.

## UI Building Blocks

### Reused as it is

- `UiInput` in `DESIGN.md` for the existing given-name and family-name fields in the contact editor and first-open sheet.
- `SettingsGroup` and `SettingsRow` for the existing contact-import preview.
- Existing contact overview and file-browser components for displaying the resolved contact name.
- `SettingsMultiSelect` for choosing share recipients and filtering shares by contact; its empty-selection behavior is extended for recipient selection.

### Extended

- The existing first-open contact-name step is prefilled with generated name parts and remains editable.
- Existing contact-import preview and acceptance use the generated pair when the imported contact has a vault identity but no usable supplied name.
- Existing file-browser contact and file-share rows resolve names from the current local contact before showing stored card or grant labels.

### New

- None. No new shared UI building block is needed.

## Technical Context

**Language/Version**: Rust (workspace toolchain) and TypeScript/Vue 3

**Primary Dependencies**: Existing Tauri, serde, haex-crdt and Vue application dependencies; no new dependencies

**Storage**: Existing synced contact `given_name` and `family_name` fields in the vault database; existing received-card and file-share records

**Testing**: Existing Rust and Node check suites; use focused existing contact and file checks during implementation

**Target Platform**: Tauri desktop and mobile clients

**Project Type**: Desktop/mobile application with Rust backend and Vue frontend

**Performance Goals**: Resolve names in constant time from the public key; no added network or relay calls

**Constraints**: Same vault key must produce the same two-part name across views and sessions; user-provided names must remain unchanged; “Ich” stays the own-contact label; generated labels must not replace contact identity keys

**Scale/Scope**: Contact creation, first-open onboarding, contact import, existing nameless vault-address contacts, and file-browser sharing views

## Constitution Check

- **Pass**: Extend existing contact-name and import flows instead of creating parallel implementations.
- **Pass**: Reuse the current contact name fields and existing UI inputs; no new shared UI component or dependency.
- **Pass**: Preserve the fixed “Ich” identity and the underlying vault public key for authorization and share operations.
- **Pass**: Keep generated names deterministic and local; no network lookups or mutable external name source.
- **Pass**: Align the onboarding and contact-sharing specifications with the new generated defaults during implementation.
- **Validation**: Use the repository's existing formatter and static checks. Behavior checks will cover generated-name stability, preservation of user names, first-open editing, imported contacts, and file-share display.

## Project Structure

### Documentation (this feature)

```text
specs/125-contact-display/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── checklists/requirements.md
└── tasks.md
```

### Source Code (repository root)

```text
src-tauri/src/contacts/share/name.rs
src-tauri/src/contacts/share/build.rs
src-tauri/src/contacts/share/preview.rs
src-tauri/src/contacts/share/merge.rs
src-tauri/src/contacts/store.rs
src-tauri/src/files/peer/contacts.rs
src-tauri/src/instances/create.rs
src/lib/onboarding/firstOpen.ts
src/components/onboarding/FirstOpenSheet.vue
src/components/contacts/EntryEditor.vue
src/components/contacts/EntryPage.vue
src/components/files/Sidebar.vue
src/components/files/ShareDialog.vue
src/components/files/SharesList.vue
src/components/settings/MultiSelect.vue
src/i18n/locales/de.json
src/i18n/locales/en.json
specs/060-contact-sharing/spec.md
specs/104-first-open-onboarding/spec.md
```

**Structure Decision**: Keep name generation in the existing Rust contacts share name module, where the vault public key and `NameParts` are already used. Reuse existing contact, onboarding, import and file-browser flows. Update the two existing feature specifications whose current onboarding/name fallback rules need to reflect the approved behavior.

## Complexity Tracking

No constitution violations or new dependencies.
