# Implementation Plan: Über-Seite

**Branch**: `129-app-version` | **Date**: 2026-12-28 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/129-app-version/spec.md`

## Summary

Add a responsive General → About settings view with the current device name, running app version, and available system information. Reuse the current device alias editor and settings building blocks. Add one typed Tauri command for OS and hardware details; keep platform-specific fields optional and omit unavailable values. Move the app version row out of General → Basic.

## Technical Context

**Language/Version**: TypeScript, Vue 3, Rust (existing Tauri 2 application)

**Primary Dependencies**: Existing `sysinfo`, `@tauri-apps/api/app`, settings registry and components; no new dependency planned

**Storage**: None; information is read at view load and not persisted

**Testing**: Existing project checks plus manual About view inspection on available desktop and mobile targets; no new automated test requested

**Target Platform**: Existing HaexVault desktop and mobile platforms

**Project Type**: Tauri desktop/mobile application with a Vue frontend

**Performance Goals**: Load the view without blocking navigation; system information collection runs off the UI thread

**Constraints**: Return only values that can be obtained on the current platform; do not expose vault data; keep alias editing behavior unchanged; labels available in German and English

**Scale/Scope**: One settings route/view, one backend read command and typed response, locale labels, and moving the existing app version display

## Reuse

### Reused as-is

- `SettingsGroup` and `SettingsRow` (`src/components/settings/Group.vue`, `src/components/settings/Row.vue`) provide sectioned responsive key/value rows.

- `useSettingsDevice` (`src/components/settings/deviceContext.ts`) supplies device identity and reload behavior.
- `getVersion` from `@tauri-apps/api/app` supplies the running app version and retains the current translated fallback.

### Extended

- `crate::hardware::graphics_adapter_names` (`src-tauri/src/hardware/mod.rs`) reuses the bounded `nvidia-smi` probe to report adapter names on CUDA builds; non-CUDA platforms return no graphics names.
- `SettingsAliasSetting` (`src/components/settings/AliasSetting.vue`) gains an optional description displayed on About; its existing save behavior and caller move with it.
- `SETTINGS_LOCATIONS` (`src/lib/settings/registry.ts`) gains `general.about` as an overview row under General.
- `SETTINGS_VIEWS` (`src/components/wm/appRoutes.ts`) maps `general.about` to the new About view.
- `BasicView.vue` drops its app-version state/row and moves its `SettingsAliasSetting` caller into About.
- The device module and central command list gain the About information command; generated bindings carry its response type.

### New

- `AboutView.vue` (`src/components/settings/AboutView.vue`) composes existing shared settings blocks into device, hardware, and operating-system sections. No new UI building block is needed.
- A typed, read-only system information response and collector under `src-tauri/src/device/about.rs`, exposed through the existing device command module. Existing self-test `Environment` was evaluated but is tied to diagnostic report generation and is not an interactive settings API; `sysinfo` already supplies the process/system details and disk usage facilities used elsewhere. Graphics names are available through the existing NVIDIA query on CUDA builds and remain optional elsewhere.

## UI Building Blocks

### Reused as-is

- `SettingsGroup` (`src/components/settings/Group.vue`) for labelled Hardware and Betriebssystem sections.
- `SettingsRow` (`src/components/settings/Row.vue`) for readable key/value rows with its narrow-container wrapping behavior.
- `SettingsAliasSetting` (`src/components/settings/AliasSetting.vue`) for the editable device name and existing validation/save feedback; extend it with the optional description prop for the About page.

### Extended

- `crate::hardware::graphics_adapter_names` (`src-tauri/src/hardware/mod.rs`) reuses the bounded `nvidia-smi` probe to report adapter names on CUDA builds; non-CUDA platforms return no graphics names.
- `SettingsAliasSetting` is extended as noted in Reuse; no shared layout building block needs a new variant or state. The settings route registry and route-to-view map gain the About location as listed under Reuse.

### New

- `AboutView.vue` (`src/components/settings/AboutView.vue`) composes existing building blocks and does not add a page-local building block.
- No new interaction or feedback pattern is introduced. Data loading is non-blocking; values that are unavailable are omitted, and alias save errors use the existing toast.

## Constitution Check

- No secrets or machine-specific paths are introduced.
- System details are read-only and limited to device information; no vault content is included.
- Existing settings building blocks and the required `DESIGN.md` conventions are used.
- No new dependency is planned; platform-specific values may be omitted when unavailable.
- The change follows the active Spec Kit workflow and the review gates.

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
src/components/settings/AboutView.vue          # New About settings view
src/components/settings/BasicView.vue          # Remove app-version display and relocate alias editor
src/components/wm/appRoutes.ts                 # Add About view mapping
src/lib/settings/registry.ts                   # Add general.about overview row
src/i18n/locales/de.json                       # German About labels
src/i18n/locales/en.json                       # English About labels
src-tauri/src/device/about.rs                  # New typed device/system information collector
src-tauri/src/device/commands.rs               # Expose About information command
src-tauri/src/device/mod.rs                  # Export the About collector module
src-tauri/src/command_list.rs                  # Register the Tauri command
src/types/bindings/                            # Generated TypeScript response type
```

**Structure Decision**: Keep the page in the settings feature, device collection in the existing device backend domain, and reuse the current settings registry, route map, alias editor and locale files. The app version remains sourced from the Tauri runtime in the frontend.

## Complexity Tracking

No constitution violations or new dependencies. The backend command is the smallest shared boundary needed to collect OS-backed values without putting platform collection in the UI.
