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
