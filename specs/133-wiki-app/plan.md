# Implementation Plan: Wiki app

**Branch**: `133-wiki-app` | **Date**: 2026-12-30 | **Spec**: [spec.md](spec.md)

## Summary

Three pull requests. The first adds every Rust command and keeps the search index in step with
synchronisation; it changes nothing visible. The second is the app for reading (US1), the third
writing, history and merging (US2). US3 is planned after them.

## Technical Context

Rust (Tauri), TypeScript, Vue 3 and Nuxt. The brain crates are already pinned at a revision that
holds pages with prose; no new dependency and no schema change. Checks: the Rust tests, clippy,
`lint`, `typecheck`, `check:design`, `check:templates`, `format:check` and a new `check:wiki`.

## Constitution Check

No violation. No path, title or text of a page leaves the vault; files stay under 500 lines.

## Reuse

- **Reused as it is**: `open_page`, `page_history`, `save_page_text`, `merge_page_text`,
  `add_page`, `page_view`, `claim_view`, `find_pages`, `search_with_prose` and their JSON views
  (`brain-kb`); `experts`, `pages_of_wiki`, `fts::rebuild`, `page_fts::rebuild` (`brain-store`);
  `ports::open`; `follow_changes` (`vault_events.rs`); `renderMarkdown`; `onVaultTablesChanged`;
  `useSidebarFrame`, `useTabRouter`.
- **Extended**: `preview.rs` hands its "open the ports and run off the runtime" to the wiki
  commands, and `in_words` serves both; `lib/agentMemory/pages.ts` gives its `escapeHtml` to
  `lib/markdown/escape.ts`; `renderMarkdown` takes a parser of `marked` that knows the links and
  claim marks of a wiki page, so the parser decides what is code; `shownDisagreement`
  (`lib/brain/decisionPreview.ts`) gives its rendering of a claim in words to
  `lib/brain/statement.ts`; the markdown policy gains the wiki's data attributes; `apps.ts`,
  `appRoutes.ts`.
- **Reused for the trash**: `rename_page`, `trash_page`, `restore_page`, `trashed_pages`
  (`brain-kb::page_state`); `find_page` says which page has a title; `onVaultTablesChanged` with
  `page*` already follows the new tables.
- **New**: `src-tauri/src/brain/wiki.rs` (the commands), `src-tauri/src/brain/search_index.rs`
  (the index after a synchronisation; nothing rebuilt it before), `src/lib/wiki/` (places, page
  text for rendering), `src/stores/wiki.ts`, `src/components/wiki/`.

## UI Building Blocks

- **Reused as it is**: `WmSidebar`, `SidebarRow`, `WmRouterView`, the window header, `UiInput`,
  `UiTextarea`, `UiButton`, the icon buttons, `UiDrawerModal`, `SettingsGroup`, `SettingsRow`,
  `ShadcnAlertDialog`, `UiButtonMenu` with `ShadcnDropdownMenu`.
- **Extended**: none.
- **New**: `BrainStatement` (a claim in words), taken out of `KnowledgeDecisionPreview`, and
  `WikiClaimCard` (a claim with quotes, source, credibility and disagreements), each with its line
  in `DESIGN.md`. For renaming and the trash: `WikiRenamePage` and `WikiTrashPage`, the dialogs of
  the two actions, and `WikiTrashNotice`, which a page, its history and its editor show.

## Design

**Commands.** All run as the user. They answer with the JSON views of `brain-kb`, with controlled
terms in the words of the window's language. A text that cannot be saved is an answer
(`refused`), not an error, so the editor can point at the line. A window command that writes is
reachable only from the app's own webview, like every command of the list.

**Search index.** A second `follow_changes` rebuilds the claim and prose index after the vault
opened and after rows of claims or page versions changed. haex-brain updates the index for its own
writes; the rebuild makes up for what came from elsewhere. The whole index is rebuilt: about 3.4
seconds for 20,000 claims in an unoptimised build. Reindexing single rows waits until that is slow.

**Marks.** haex-brain says which statement is verified. The text shows a numbered mark where a
claim is referenced, linked to the claim's card below, and a line says that text without a mark is
an own note. A mark whose claim is retired, disputed, removed or missing looks different and says
so in words.

**Embeds.** An embedded claim alone on its line splits the rendered text; its card stands between
the two parts. An embedded page is shown as a link.

**Editor (US2).** Plain Markdown in a text field with a preview. The draft lives in a store by
page, so closing a window keeps it, until it is saved or discarded, with the version it started from; that version is the
parent of the save, so a change made meanwhile becomes a conflict instead of being overwritten.

**Renaming and the trash (US2).** Both are actions on the whole page and stand in its menu, apart
from the buttons for its text. After a page went to the trash the view stays on it: it says where
the page is and restores it with one click, which is also the way to undo. The trash is a place of
its own in the sidebar. haex-brain decides what rests and which titles are free; the vault only
asks it which page holds a title, to say why it is refused.
