# Implementation Plan: Knowledge-base settings views

**Branch**: `130-knowledge-settings-views` | **Date**: 2026-12-28 | **Spec**: [spec.md](spec.md)

## Summary

This plan covers User Story 1. The permitted sources and the validity per claim type move from
`KnowledgeView.vue` to two sub views of `ai.knowledge`. User Story 2 (suggestions, wildcards) is
planned after haex-brain ships its FR-113 and FR-114.

## Technical Context

TypeScript, Vue 3 and Nuxt. No Rust, storage or action change: the three views read
`brain_settings` and write through `settings.knowledge.set` as today. Checks: `check:settings`,
`lint`, `typecheck`, `check:design`, `check:templates`, `format:check`.

## Constitution Check

No violation. Shared building blocks only (`DESIGN.md`), errors as toasts, settings apply on
entry, no file over 500 lines, no new dependency.

## Reuse

- **Reused as it is**: `parseCount`, `addSource` (`src/lib/settings/knowledge.ts`); `subView`
  (`src/lib/settings/registry.ts`); `onVaultTablesChanged` (`src/composables/useVaultData`);
  the action `settings.knowledge.set`.
- **Extended**: `registry.ts`, `appRoutes.ts` and `scripts/settings-location-paths.ts` each gain
  `ai.knowledge.sources` and `ai.knowledge.validity`; both locale files gain their location texts.
- **New**: `src/composables/useKnowledgeSettings.ts`, the load, refresh and queued change logic
  now inside `KnowledgeView.vue`, needed by three views; `SourcesView.vue` and
  `ValidityView.vue` in `src/components/settings/knowledge/`, holding the groups moved out of
  `KnowledgeView.vue`.

## UI Building Blocks

- **Reused as it is**: `SettingsGroup`, `SettingsRow` (with `to` for the two links),
  `SettingsField`, `UiInput`, `UiButton`, `UiButtonDelete`.
- **Extended**: none.
- **New**: none.

## Design

`useKnowledgeSettings(draftsFor)` returns `view`, `drafts`, `errors` and `changeAsync`. Each view
says which number fields it edits, so a remote change still keeps what is being typed. The
address field of the sources view is its own ref, which a reload does not touch.

Research, data model and contracts: none, no data or interface changes.

---

# Plan: User Story 2 (2026-12-29)

## Summary

haex-brain ships FR-113 and FR-114 (PR haexhub/haex-brain#95). The vault bumps the five brain
crates to that revision, hands the catalog to the view, checks a new entry with
`AddressPattern::parse` and offers suggestions and a reach chooser on the sources view. No storage
change: a permitted source stays one string of the settings.

## Reuse

- **Reused as it is**: `Catalog::builtin` and `AddressPattern::parse` (`brain-sources`);
  `useKnowledgeSettings`; the action `settings.knowledge.set`.
- **Extended**: `KnowledgeSettingsView` (`brain/commands.rs`) gains `catalog`; `settings::set`
  refuses a new entry that is no pattern; `addSource` (`src/lib/settings/knowledge.ts`) becomes
  `addSources`, for one source or a topic; `scripts/check-knowledge-settings.ts`.
- **New**: `src-tauri/src/brain/sources.rs` (catalog and refusal as the window sees them, command
  `brain_check_source`); `reachPattern` in `src/lib/settings/knowledge.ts`; `SourceAddForm.vue`
  and `SourceSuggestions.vue` in `src/components/settings/knowledge/`.

## UI Building Blocks

- **Reused as it is**: `SettingsGroup` (with `radio`), `SettingsRow`, `SettingsOptionRow`,
  `UiInput`, `UiButton`, `UiButtonDelete`.
- **Extended**: none.
- **New**: none. The two new components arrange these.

## Design

The chooser only builds a string from what was typed; whether it is a pattern is decided in Rust.
A typed wildcard is taken as typed. A refusal stands under the field. A suggestion is permitted when
the list holds exactly its address; it is then removed in its row. The other permitted addresses are
listed as own ones above the address field (`ownSources`).
