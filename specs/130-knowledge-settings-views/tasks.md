# Tasks: Knowledge-base settings views

**Scope**: User Story 1. User Story 2 gets its tasks after haex-brain FR-113 and FR-114 exist.

## Phase 3: User Story 1 - Two views of their own

**Independent test**: [quickstart.md](quickstart.md)

- [x] T001 [US1] Move the load, refresh and queued change logic of `src/components/settings/knowledge/KnowledgeView.vue` to `src/composables/useKnowledgeSettings.ts`
- [x] T002 [P] [US1] Create `src/components/settings/knowledge/SourcesView.vue` with the group of permitted sources
- [x] T003 [P] [US1] Create `src/components/settings/knowledge/ValidityView.vue` with the validity per claim type
- [x] T004 [US1] Leave in `KnowledgeView.vue` the two links and the two limits
- [x] T005 [US1] Register `ai.knowledge.sources` and `ai.knowledge.validity` in `src/lib/settings/registry.ts`, `src/components/wm/appRoutes.ts` and `scripts/settings-location-paths.ts`, with texts in `src/i18n/locales/de.json` and `en.json`
- [x] T006 [US1] Run `check:settings`, `lint`, `typecheck`, `check:design`, `check:templates` and `format:check`
