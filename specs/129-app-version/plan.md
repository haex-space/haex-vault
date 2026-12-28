# Implementation Plan: App-Version anzeigen

**Branch**: `129-app-version` | **Date**: 2026-12-28 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/129-app-version/spec.md`

## Summary

Show HaexVault's running application version in the existing General → Basic settings view. Read the version from the Tauri app runtime so the value describes the launched application, and use the specified fallback if the runtime cannot provide it. Reuse the current settings group and row without adding a component or backend command.

## Technical Context

**Language/Version**: TypeScript, Vue 3, Rust (existing Tauri 2 application)

**Primary Dependencies**: Existing `@tauri-apps/api/app` and settings components

**Storage**: N/A; the runtime version is read-only and not persisted

**Testing**: Manual UI validation in the existing app; no automated test added for this display-only change

**Target Platform**: Existing HaexVault desktop and mobile platforms

**Project Type**: Tauri desktop/mobile application with a Vue frontend

**Performance Goals**: Show the version when the General → Basic settings view opens, without blocking the view

**Constraints**: Use the running app's version, keep the UI usable while it loads, and display a translated fallback on failure

**Scale/Scope**: One read-only row in the General → Basic settings view and locale strings

## Reuse

- **Reused as-is**: `SettingsGroup` and `SettingsRow` (`src/components/settings/Group.vue`, `src/components/settings/Row.vue`) already provide the settings layout and key/value row pattern.
- **Existing version data evaluated**: `Environment.appVersion` in self-test reports (`src/types/bindings/Environment.ts`, `src-tauri/src/selftest/report.rs`) already represents a version, but it is coupled to a self-test report and is only shown after a run in `RunView.vue`. It does not serve the always-available settings view.
- **New**: No new component or shared service is needed. The existing General settings view can display the app’s runtime version inline. I’ll use the app version source directly and include a fallback for unavailable values.

## Constitution Check

- No secrets or machine-specific paths are introduced.
- The change is a read-only UI feature; no storage or external interface is added.
- The existing settings building blocks are reused as documented in `DESIGN.md`.
- The feature follows the required Spec Kit review gates and does not change project instructions or governance.

**Gate result**: Pass.

## Project Structure

### Documentation (this feature)

```text
specs/129-app-version/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
└── checklists/requirements.md
```

### Source Code

```text
src/components/settings/BasicView.vue  # Add the version row to General → Basic
src/i18n/locales/de.json               # German label and fallback
src/i18n/locales/en.json               # English label and fallback
```

**Structure Decision**: Extend the existing General → Basic view and existing locale files. No route, shared component, backend command, or persisted model is needed.

## Complexity Tracking

No constitution violations or added architectural complexity.
