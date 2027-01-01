# Feature Specification: Wiki app

**Feature Branch**: `133-wiki-app`

**Created**: 2026-12-30

**Status**: Draft

**Input**: User description: "When do we have a real wiki that the user can browse and maintain, like Obsidian?"

The wiki belongs to haex-brain (its spec 001, Story 10, FR-101 to FR-116). Its crates parse, store, search and link the pages. This feature is the app in the vault that shows and edits them; it is task T172 there.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Browse the wiki (Priority: P1)

A user opens "Wiki" from the launcher, sees the pages of their wikis, opens one, reads its text and its claims with their sources, and follows links in both directions.

**Why this priority**: Today what the knowledge base holds is only reachable by asking in the chat.

**Independent Test**: Let the assistant create two pages and a claim with a quote; open the app, open the page and see the claim with quote, source and credibility; search a word of the claim.

**Acceptance Scenarios**:

1. **Given** pages of two experts, **When** the user opens the app, **Then** the sidebar lists both wikis by name with their pages by title.
2. **Given** a page with claims, **When** the user opens it, **Then** every claim shows its statement in words, each quote with its source, its credibility, its age when expired, and its open disagreements.
3. **Given** a text that references a claim, **When** the page is shown, **Then** the statement carries a mark that leads to that claim, and the page says that text without a mark is the user's own note.
4. **Given** a reference to a claim that is retired, disputed, removed or not on this device, **When** the page is shown, **Then** the mark says so and is not dropped.
5. **Given** an embedded claim, **When** the page is shown, **Then** its card stands in its place, never the bare statement.
6. **Given** a link to a page, **When** the user follows it, **Then** that page opens, back returns, and its backlinks include the first page. A title mentioned elsewhere without a link is listed as an unlinked mention.
7. **Given** a search, **When** words match titles, own texts or claims, **Then** pages and claims are listed apart, and a page found by its text is marked as own text.
8. **Given** an empty knowledge base, **When** the user opens the app, **Then** a short text says what a wiki page is and how to get the first one.

### User Story 2 - Write and maintain pages (Priority: P1)

A user creates a page, writes its text in Markdown with `[[links]]`, and changes it later without losing an earlier version.

**Why this priority**: Without it the user cannot shape the wiki. It needs Story 1 to show the result.

**Independent Test**: Create a page, link a page that does not exist yet, save, follow the link and create that page from there; edit the first page twice and read the first version in the history.

**Acceptance Scenarios**:

1. **Given** the app, **When** the user creates a page, **Then** they name it and choose a wiki or name a new one, and the editor opens. A title the wiki already has is refused at the field.
2. **Given** the editor, **When** the user saves, **Then** one new version is stored for the whole editing session, and the page shows it.
3. **Given** unsaved text, **When** the user leaves the page or closes and reopens the editor in the same tab, **Then** the text is still there until it is saved or discarded.
4. **Given** a text with raw HTML, over 256 KiB or with a nested property, **When** the user saves, **Then** nothing is stored, the text stays in the editor, and the reason with its line is shown.
5. **Given** a link to a page that does not exist, **When** the user follows it, **Then** the app offers to create it with that title.
6. **Given** a page with versions, **When** the user opens its history, **Then** each version shows author, time and reason and its text can be read. Restoring one saves its text as a new version.
7. **Given** a page changed on two devices, **When** both have synchronised, **Then** the page says so and shows every version; saving the merged text ends the conflict and keeps all versions in the history.
8. **Given** a typed statement that shall count as knowledge, **When** the user proposes it with a source, **Then** it goes through intake as a claim. Saving a text never creates one.
9. **Given** a page that others link to, **When** the user renames it, **Then** it has the new title everywhere, no text changes, and a link with the earlier title still opens it.
10. **Given** a title that another page has or had, or that belongs to a page in the trash, **When** the user gives it to a page, new or renamed, **Then** it is refused at the field, which says which of these it is.
11. **Given** a page, **When** the user moves it to the trash, **Then** the app first says how many claims rest with it; afterwards neither the page nor its claims are in the lists, the search or the graph. A link to it still opens it, and the page says where it is.
12. **Given** a page in the trash, **When** the user restores it, there or on the page, **Then** its text, versions and claims are back. Until then it is not changed.

### User Story 3 - Find connections (Priority: P2)

A user filters pages by tag and property and looks at how pages are linked.

**Why this priority**: It pays off once the wiki has grown.

**Independent Test**: Tag two of three pages; the filter shows exactly these two. The graph shows the links between pages, and a click opens a page.

**Acceptance Scenarios**:

1. **Given** tags and properties in page texts, **When** the user picks one, **Then** exactly the pages that carry it are listed.
2. **Given** linked pages, **When** the user opens the graph, **Then** pages and their links are shown and a page opens from it.

### Edge Cases

- A page changes while it is open, by the assistant or another device: the view follows; the editor keeps the typed text, and saving it leaves both versions as a conflict.
- Text and claims that another device wrote are found by the search of this device.
- A page has claims and no text, or text and no claims: the missing part is not shown as an error.
- Two wikis have a page with the same title: a link leads to the page of its own wiki.
- `[[Title]]` or `{{claim:...}}` inside code stays as typed.
- A page goes to the trash on another device while its text is edited here: the editor says so, keeps the typed text and saves again once the page is restored.
- A link leads to a page that was opened by an old address and does not exist: the app says so.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: The wiki MUST be a built-in app of the launcher, usable in several windows, on a phone as well.
- **FR-002**: Pages, links, marks, search hits, versions and refusals MUST come from haex-brain. The vault MUST NOT parse links, tags, properties or claim references into data by rules of its own; it only renders them.
- **FR-003**: The app MUST show claims only with their provenance, and own text as own text (haex-brain FR-103, FR-110).
- **FR-004**: One editing session MUST store one version. Saving is an action of the user, not a pause in typing.
- **FR-005**: No text MUST be lost: not by a refused save, by leaving the editor, or by a change from another device.
- **FR-006**: Every function MUST work without a language model and offline.
- **FR-007**: Page text MUST be shown sanitised, without raw HTML and without loading anything from the network.
- **FR-008**: What arrives from another device MUST be added to the search index of this device, for texts and for claims.
- **FR-009**: Neither page titles nor text MUST appear in tab titles, paths or logs; paths carry ids only. The query of the start page carries what the user looks for: the typed words, or the picked tag or property value. Who may read the state of the windows can read it there, as with the search of every app.
- **FR-010**: The user MUST be able to rename a page (haex-brain FR-115). The app MUST NOT rewrite any text for it.
- **FR-011**: The user MUST be able to move a page to a trash and to restore it from there (haex-brain FR-116). Before, the app MUST name the number of claims that rest with it. Nothing is deleted for good.

### Not in this feature

Deleting a page for good. Whiteboards, journal pages, templates, folders, attached files, database views, block references and queries in the text (later milestones of haex-brain), plugins and notes as files on disk (not planned). The chat tools for page texts are haex-brain T171.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: From the launcher, any page is open in at most three clicks or by typing part of its title.
- **SC-002**: In a test with refused saves, a closed editor and a change from another device, no typed text is lost.
- **SC-003**: A page with 100 claims opens in under one second on the development computer.
- **SC-004**: Every statement shown as knowledge has a visible source.

## Assumptions

- The language of page texts is German for sentence rules, as in haex-brain; the app itself is in German and English.
- Story 1 is useful alone, because the assistant already creates pages and claims.
