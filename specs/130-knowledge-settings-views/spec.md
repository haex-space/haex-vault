# Feature Specification: Knowledge-base settings views and source suggestions

**Feature Branch**: `130-knowledge-settings-views`

**Created**: 2026-12-28

**Status**: Draft

**Input**: User description: "The validity per claim type gets its own view. The permitted sources get their own view too, an overview page with suggestions. No source is active by default, the user does that. Without an easier start everyone is overwhelmed, so ship suggestions that show what is meant and how it works."

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Two views of their own (Priority: P1)

The page "KI → Wissensbasis" no longer holds the list of sources and the eight validity fields. It links to "Erlaubte Quellen" and "Gültigkeit je Aussageart"; the two limits (revision attempts, archive report age) stay on it.

**Why this priority**: The page is too long to understand, and the sources view is where the suggestions go. It needs nothing from haex-brain.

**Independent Test**: Open "KI → Wissensbasis", open each view, change a value, go back; the value is kept.

**Acceptance Scenarios**:

1. **Given** the knowledge-base page, **When** the user opens "Erlaubte Quellen", **Then** a view shows the permitted sources and the form to add one.
2. **Given** the knowledge-base page, **When** the user opens "Gültigkeit je Aussageart", **Then** a view shows the eight claim types with their defaults and fields.
3. **Given** a settings search for "Quellen" or "Gültigkeit", **When** the user picks the hit, **Then** the matching view opens.

### User Story 2 - Understand and add a suggested source (Priority: P2)

A new user sees what a permitted source is and adds suggestions by topic.

**Why this priority**: An empty list with an address field does not tell a user what to enter.

**Independent Test**: In a new vault, open "Erlaubte Quellen", add one suggestion, ask the agent for a claim from a page within its reach.

**Acceptance Scenarios**:

1. **Given** a new vault, **When** the user opens "Erlaubte Quellen", **Then** nothing is permitted, a short explanation says what the agent may do with a permitted source, and suggestions are listed by topic.
2. **Given** a suggestion, **When** the user looks at it, **Then** name, address pattern, language, kind of publisher and a verified license (or "unbekannt") are visible.
3. **Given** a suggestion or a topic, **When** the user adds it, **Then** its button to permit becomes the button to remove, it is not listed a second time, and nothing is fetched.
4. **Given** an added suggestion, **When** the user removes it, **Then** it is no longer permitted and is offered again.
5. **Given** an own address, **When** the user enters it, **Then** they choose "this page" (preselected), "this path" or "whole website", optionally "with subdomains", and see the resulting pattern before adding it.
6. **Given** a typed pattern with `*.` at the start of the host or `/*` at the end of the path, **When** the user adds it, **Then** it is taken as typed; another wildcard in the host, or one on a public suffix, is refused with the reason. A `*` elsewhere in a path is an ordinary character.

### Edge Cases

- An address added by hand equals a suggestion: the suggestion shows as permitted and the address is not listed among the own ones.
- A source permitted before this change keeps permitting exactly that address.
- `*.example.org` does not include `example.org`; the view says so when "with subdomains" is chosen.
- The knowledge base fetches by itself; no browser right of an agent profile applies to it.
- Sources are permitted for the whole vault and synchronised; the view says so.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: "KI → Wissensbasis" MUST link to a view for the permitted sources and a view for the validity per claim type, and MUST NOT repeat their content.
- **FR-002**: Both views MUST be found by the settings search and reachable by the same navigation as other settings views.
- **FR-003**: Changes MUST keep today's behaviour: applied on entry, checked in Rust, not callable by an agent.
- **FR-004**: The sources view MUST explain in plain words what permitting a source does and what the choices and the two wildcards mean.
- **FR-005**: The sources view MUST offer the catalog of haex-brain (its FR-114) by topic. The vault MUST NOT keep a list of its own.
- **FR-006**: No source MUST be permitted without an action of the user.
- **FR-007**: The address pattern of each permitted source (haex-brain FR-113) MUST be shown. The vault MUST NOT match or refuse patterns by rules of its own.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: In a new vault, a user gets from "KI → Wissensbasis" to a permitted suggested source in at most three clicks.
- **SC-002**: A new vault has zero permitted sources.
- **SC-003**: After adding a suggestion, a page within its reach is fetched and a page outside it is reported as not permitted.

## Assumptions

- User Story 1 can be delivered alone. User Story 2 needs haex-brain FR-113 and FR-114 first.
- First topics: general knowledge (German and English Wikipedia), web and standards (RFC Editor, W3C, MDN), programming (Rust and Python documentation), German law (gesetze-im-internet.de). The catalog lives in haex-brain.
