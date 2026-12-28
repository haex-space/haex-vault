# Tasks: App-Version anzeigen

**Input**: Design documents from `specs/129-app-version/`

**Prerequisites**: `plan.md`, `spec.md`, `research.md`, `data-model.md`, and `quickstart.md`

**Tests**: No automated test is requested. T003 is a manual UI validation from the approved quickstart.

## Phase 3: User Story 1 - Installierte Version finden (Priority: P1) 🎯 MVP

**Goal**: Show the running HaexVault app version in the General → Basic settings view on supported platforms.

**Independent Test**: Open General → Basic settings and compare the displayed value with the running app version. If the runtime request fails, confirm that a localized fallback is displayed.

### Implementation

- [x] T001 [US1] Add `settings.appVersion.title` and `settings.appVersion.unavailable` in German and English in `src/i18n/locales/de.json` and `src/i18n/locales/en.json`.
- [x] T002 [US1] In `src/components/settings/BasicView.vue`, load the running app version with `getVersion` from `@tauri-apps/api/app` and show it in a read-only `SettingsGroup`/`SettingsRow`; use `settings.appVersion.unavailable` if loading fails.
- [ ] T003 [US1] Manually validate the version row on desktop and a supported mobile platform using `specs/129-app-version/quickstart.md`.

## Dependencies & Execution Order

### User Story Dependencies

- **User Story 1 (P1)**: No dependency on other stories.

### Within User Story 1

- T001 precedes T002 because the settings view uses the locale keys.
- T002 precedes T003 because the UI must be present before manual validation.

## Parallel Opportunities

- None: the locale strings must exist before the settings view references them, and validation depends on both changes.

## Implementation Strategy

### MVP First

Complete T001 and T002 for the visible version row and fallback, then complete T003 against the approved quickstart on the available supported platforms.

## Notes

- No shared component, backend command, persisted model, or automated test file is needed.
- Keep the row in the existing General → Basic settings view and use the Tauri runtime version source described in `research.md`.
- T003 remains unchecked: the Android debug APK build failed in generated `Logger.kt` with `Unresolved reference 'BuildConfig'`, so on-device UI validation could not run.
