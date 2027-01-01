# Tasks: Wiki app

Each phase is one pull request. Tests come with the code they test and are written first.

## Phase 1: Foundation (Rust)

- [x] T001 Take the "open the ports, run off the runtime" part out of `src-tauri/src/brain/preview.rs` for the wiki commands
- [x] T002 [US1] `src-tauri/src/brain/wiki.rs` with `wiki_tests.rs`: contents (experts with pages), page (text, claims, links, terms in words), search (pages apart from claims), history
- [x] T003 [US2] In the same file: add a page, save a text, merge heads, with refusals as answers
- [x] T004 Register the commands in `src-tauri/src/command_list.rs`; bindings for the refusal
- [x] T005 [US1] `src-tauri/src/brain/search_index.rs` with tests: rebuilt after opening and after a synchronisation (FR-008)

## Phase 2: User Story 1 - Browse the wiki

- [x] T006 [US1] `src/lib/markdown/escape.ts` out of `src/lib/agentMemory/pages.ts`; `src/lib/brain/statement.ts` and `BrainStatement` out of the decision preview
- [x] T007 [US1] `src/lib/wiki/`: places of the app; page text to parts for rendering (links, marks, embeds, properties left out), with `scripts/check-wiki-*.ts` and `check:wiki`
- [x] T008 [US1] Register `system.wiki` with icon, texts and routes; frame, sidebar with search, header
- [x] T009 [US1] Page view with claim cards, marks, backlinks and mentions; empty state; following changes
- [x] T010 [US1] `DESIGN.md` lines; end-to-end scenario: a claim made in the chat is read in the app

## Phase 3: User Story 2 - Write and maintain pages

- [x] T011 [US2] Create a page, also from a link without a page
- [x] T012 [US2] Editor with preview, draft store, save and refusals
- [x] T013 [US2] History with restore; conflict view and merge
- [x] T014 [US2] Propose a statement with its source from the page through the existing intake
- [x] T015 [US2] End-to-end scenario: write, link, edit, restore

## Phase 4: User Story 3 - Find connections

Two pull requests: the filter first, then the graph.

- [x] T016 [US3] The tags and properties in use with their number of pages (`brain_wiki_labels`); the search looks among the pages of a tag or property
- [x] T017 [US3] Sidebar with tags and properties; the pages that carry one; tags and properties of a page lead there; end-to-end step in `wiki-write`
- [x] T018 [US3] Graph of the pages of a wiki and their links (`brain_wiki_graph`, d3-force places the points); a click opens the page; from a page only what it is linked with; end-to-end step in `wiki-write`

## Phase 5: User Story 2 - Rename pages and the trash

One pull request, after haex-brain has FR-115 and FR-116 (its T188 is this phase).

- [x] T019 [US2] `src-tauri/src/brain/wiki/page_state.rs` with tests: rename, move to the trash and back, the list of the trash; adding a page moves there, since both say why a title is not free
- [x] T020 [US2] Menu of a page with "Rename" and "Move to the trash"; the confirmation names the claims; the page, its history and the editor while it is in the trash; links that lead there look different
- [x] T021 [US2] Trash with restore; `DESIGN.md` lines; end-to-end step in `wiki-write`
