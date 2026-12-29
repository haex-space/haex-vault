# Tasks: Über-Seite

**Input**: Design documents from `specs/129-app-version/`

**Prerequisites**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md), [data-model.md](data-model.md), [quickstart.md](quickstart.md)

**Tests**: No test tasks were requested in the specification.

## Phase 1: User Story 1 - Geräte- und App-Informationen ansehen (Priority: P1)

**Goal**: Nutzer sehen Gerätename, laufende App-Version und verfügbare Hardware-/Systemdaten unter Einstellungen → Allgemein → Über und können den Gerätenamen wie bisher bearbeiten.

**Independent Test**: Über-Seite aus der allgemeinen Einstellungsübersicht öffnen, verfügbare Werte und deren Beschriftungen prüfen, einen Wert ändern und bestätigen, dass keine leeren optionalen Zeilen erscheinen.

- [x] T001 [P] [US1] Implement the typed read-only system information collector in `src-tauri/src/device/about.rs` and extend the bounded NVIDIA query in `src-tauri/src/hardware/mod.rs` to return graphics adapter names for CUDA builds; use existing `sysinfo` and platform sources for model, memory, processor, disk capacities, OS, architecture, kernel, desktop environment and window system.
- [x] T002 [US1] Expose the About information command in `src-tauri/src/device/commands.rs`, export the module in `src-tauri/src/device/mod.rs` and register it in `src-tauri/src/command_list.rs`, and generate its TypeScript binding under `src/types/bindings/` (depends on T001).
- [x] T003 [P] [US1] Add `general.about` as a General overview row in `src/lib/settings/registry.ts` and map it to the About view in `src/components/wm/appRoutes.ts`.
- [x] T004 [P] [US1] Add German and English About section, field and unavailable-version labels in `src/i18n/locales/de.json` and `src/i18n/locales/en.json`.
- [x] T005 [US1] Create `src/components/settings/AboutView.vue` with the existing `SettingsGroup`, `SettingsRow` and `SettingsAliasSetting`; extend `src/components/settings/AliasSetting.vue` with an optional description prop, load the typed system data and running app version, format byte values, and omit missing optional values (depends on T002, T003 and T004).
- [x] T006 [US1] Remove the moved device alias editor and app-version row/state from `src/components/settings/BasicView.vue` while preserving the other General → Basic settings (depends on T005).

## Phase 2: Polish

**Purpose**: Confirm the completed page matches the approved spec and project conventions.

- [x] T007 [US1] Update existing settings route expectations and alias flows in `scripts/check-settings.ts`, `scripts/check-settings-overview.ts`, `scripts/settings-location-paths.ts` and `scripts/e2e/scenarios/settings-search.test.ts`, `scripts/e2e/scenarios/settings-categories.test.ts`, `scripts/e2e/scenarios/settings-save-on-selection.test.ts`, `scripts/e2e/scenarios/settings-federation.test.ts` and `scripts/e2e/scenarios/settings-color-scheme.test.ts`.
- [x] T008 [US1] Review the completed About view against `specs/129-app-version/quickstart.md` and the responsive settings conventions in `DESIGN.md`.

## Dependencies & Execution Order

- T001 must complete before T002.
- T003 and T004 can run alongside T001 because they touch separate files.
- T005 depends on the command binding and route registration; it can use the locale keys established by T004.
- T006 depends on T005 so the alias editor and version display have a destination before removal.
- T007 updates existing settings route and alias expectations after the move.
- T008 follows all implementation tasks.

## Parallel Opportunities

- T001, T003 and T004 can run in parallel because they edit separate backend, route and locale files.

## Implementation Strategy

Complete the backend data command, register the destination, and add translations. Then compose the About view from existing components, move the alias and app-version display, and review the result against the quickstart and responsive design rules.

## Notes

- `[P]` marks tasks that edit separate files and have no dependency on unfinished work.
- `[US1]` maps each implementation task to the single approved user story.
- No new UI building block or duplicate alias/version source is planned.
