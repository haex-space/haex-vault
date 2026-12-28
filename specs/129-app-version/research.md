# Research: App-Version anzeigen

## Decision: Read the version from the running Tauri application

Use the existing Tauri app API's `getVersion()` from `@tauri-apps/api/app` in the General → Basic settings view. Keep the row visible while the request resolves, then show the returned version or the translated fallback when the call fails.

**Rationale**: This API reports the application runtime's configured version. The codebase already depends on the Tauri app API (`src/plugins/actions.client.ts` imports `onBackButtonPress` from the same module). Reading the runtime avoids treating a package or report version constant as the UI's answer.

**Alternatives considered**:

- Read `Environment.appVersion` from self-test output: rejected because it is available only as part of a self-test report, which requires running the self-test first.
- Add a new Rust command: rejected because the existing Tauri app API already exposes the running application version.
- Read the frontend package version: rejected because package metadata is not the runtime's application API and may differ from packaged app configuration.

## Decision: Reuse the existing settings row

Place the read-only version in the description of a `SettingsRow` inside a `SettingsGroup` in `BasicView.vue`.

**Rationale**: `DESIGN.md` identifies `SettingsGroup` as the boxed list and `SettingsRow` as the title plus one-line description and control layout. This is a read-only value, so the existing description line fits without a new design building block.

**Alternatives considered**:

- Add a new settings page or route: rejected because the value belongs with general app information and does not need a separate destination.
- Add a shared version component: rejected because this display is used in one location and requires no reusable behavior.

## Version-source note

At planning time, frontend package metadata declares `3.2.1`, while `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` declare `3.3.1`. The UI will use the Tauri runtime API so it shows the version of the running app instead of choosing frontend package metadata as a second source of truth.
