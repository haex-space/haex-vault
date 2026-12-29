# Research: Über-Seite

## Decision: Reuse the existing settings route and row system

**Rationale**: `SETTINGS_LOCATIONS` groups overview destinations under General and `SETTINGS_VIEWS` maps each location to a Vue view. `SettingsGroup` and `SettingsRow` already provide labelled sections and responsive values. Adding a dedicated shared component is unnecessary.

**Alternatives considered**: A standalone page outside Settings would not match the approved navigation location or current settings structure.

## Decision: Reuse device identity and alias editing

**Rationale**: `useSettingsDevice()` provides the current device identity; `SettingsAliasSetting` already saves through `settings.device.setAlias`, validates empty values and reports failures. Reusing these preserves existing behavior.

**Alternatives considered**: A second alias editor would duplicate validation and action handling.

## Decision: Keep app version in the frontend runtime API

**Rationale**: `getVersion()` from `@tauri-apps/api/app` reads the running app's version and the existing Basic view already handles load failure with a translated fallback. Move this behavior to About without adding a backend version field.

**Alternatives considered**: Self-test `Environment.appVersion` is created for reports and is not an interactive settings interface.

## Decision: Collect system values through one typed, read-only Tauri command

**Rationale**: System information is platform-dependent and already collected in Rust in related areas. A typed command keeps collection out of the Vue view and can return optional values without blank rows. `sysinfo` is already a dependency and is used for system, memory, CPU and disk information. Existing code reads the Android device model through the Android plugin and uses `sysinfo::Product::name()` on desktop.

**Alternatives considered**: Calling unrelated report or download-check functions from the view would couple the About page to those workflows. Duplicating platform queries in TypeScript would create a second collection path.

## Decision: Graphics adapter names are optional

**Rationale**: The repository already has a bounded NVIDIA query for CUDA VRAM; its query runner can also return adapter names on CUDA builds, while other platforms have no current inventory source. The collector should report adapter names only where an existing native platform source can provide them and must not add a broad graphics dependency just for this page. The view omits an unavailable field.

**Alternatives considered**: A new cross-platform graphics API dependency would add build/runtime surface to a read-only settings page and is not justified by the current codebase.

## Decision: Do not add a public contract directory

**Rationale**: The response is an internal Tauri command contract between this app's Vue frontend and Rust backend. Generated bindings and the feature data model document its shape; there is no external API.

**Alternatives considered**: A standalone public contract would duplicate an internal, generated interface.
