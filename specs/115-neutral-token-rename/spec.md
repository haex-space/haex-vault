# Feature Specification: haex-vault moves to the renamed neutral tokens (design system, step 3a)

**Feature Branch**: `feat/neutral-rename`

**Created**: 2026-12-07

**Status**: Implemented (check by eye T016 open)

**Input**: User description (operator, 2026-12-07): design system step 3a. haex-vault moves to the renamed neutral
tokens of the shared UI layer: bump the layer's pin to the release of step 1; remove the local colour overrides the
layer now provides; rename every old neutral use in `src/` (neutral `secondary` to `muted`, `accent` to `hover`,
`sidebar-accent` to `sidebar-hover`, with their `-foreground` tokens), found with the layer's design check in migration
mode; adapt the appearance code so the tints and the shim for extensions use the new names; run the check for the host
with its migration mode on (the description first said "then off"; see Clarifications). Both colour schemes must look the same as before. Out of scope: the seven
appearance controls instead of five, the colour literals the check lists, the migration of the extensions (step 4).
The design is
[`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md), "Rollout" step
3 and the decision on the names of the roles; step 1 is [spec 107](../107-design-system-tokens/spec.md), step 2 is
[spec 108](../108-extension-host-tokens/spec.md).

## Background

The shared UI layer changed the meaning of two names. In the old shadcn theme `secondary` and `accent` were neutral
greys (the background of a chip, of a hovered row). In the layer of step 1 `secondary` is a **brand** role, like
`primary`, and the neutral meanings are `muted` (a quiet surface) and `hover` (a hovered or selected row), with
`sidebar-hover` for the sidebar. `accent` is gone.

haex-vault still pins the layer from before that change, and its own stylesheet and appearance code still use the old
names. Until it moves, two things hold it back: it cannot take the new layer (a `bg-accent` would paint nothing, a
`bg-secondary` would turn into a brand colour on a place meant to be quiet), and it sends extensions the neutral
values through a shim that translates the old names on the way out (spec 108). The design decided the rename happens
in one pass in every repository, so no screen shows the old and the new meaning side by side.

The layer's design check can list every old neutral use (its migration mode). Run on the host's `src/` today it finds
40 old neutral uses in 25 files, and 22 colour literals in other places.

## Clarifications

### Session 2026-12-07

- Q: What does the host's check do with the 22 colour literals? → A: Option A. The check is binding from this change
  on, but only for the old neutral names; the literals get their own follow-up and are silenced meanwhile by one
  exception with a reason (the check has no switch for its colour rules, so the exception names those three rules
  and the host's source), which the check itself reports the day it silences nothing.
- Q: Does the host turn the check's migration flag off at the end? → A: No, not in this change (decided in the plan,
  analysis finding F1). The layer lists old neutral names only while the flag is on; with it off, a new `bg-accent` would
  paint nothing and no check would say so. The flag goes off in the change that first uses the brand `secondary` in the
  host (step 3b).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Nothing on screen changes (Priority: P1)

A person who uses haex-vault sees the same screens after the change as before it, in the light and in the dark scheme,
with the default appearance and with a changed one. Rows highlight on hover and selection as before, chips and quiet
surfaces keep their grey, the sidebar entry keeps its highlight.

**Why this priority**: The rename is a refactoring for the person; any visible change is a regression.

**Independent Test**: Read the painted colour of every neutral token in both schemes before and after, at the default
appearance and with a tinted one; they are equal. Open the places that used the old names (a list row, a menu item, a
dock item, the launcher, a file row) and check the hover and the selected state in both schemes.

**Acceptance Scenarios**:

1. **Given** the default appearance in the light scheme, **When** the person hovers a list row, **Then** the row gets
   the same highlight as before.
2. **Given** the dark scheme, **When** the person selects an entry in the chat list, **Then** the selected entry has
   the same background as before.
3. **Given** a vault whose appearance has a tint for the "component" surfaces, **When** it is opened after the change,
   **Then** the quiet surfaces, hover and selection show the same tinted colours as before.

---

### User Story 2 - The tints keep working under the new names (Priority: P1)

A person changes the tint of the component surfaces in the appearance settings. The hover, the selection, the quiet
surfaces, the input and the borders follow it as before, and the brand colours stay as they are.

**Why this priority**: The appearance settings are the one place where the person chooses colours; after the rename
the "component" tint must drive the neutral tokens under their new names and must never touch a brand role.

**Independent Test**: Change the component tint and read the neutral tokens; they change, `secondary` and `tertiary`
(brand roles) do not.

**Acceptance Scenarios**:

1. **Given** the appearance settings, **When** the person changes the component tint, **Then** the quiet surfaces,
   the hover and the sidebar hover change in the same frame.
2. **Given** the same change, **When** the brand roles are read, **Then** they are unchanged.
3. **Given** an appearance stored before the change, **When** the vault is opened, **Then** it applies with the same
   result as before (the stored data does not change).

---

### User Story 3 - Extensions get the neutral values without a translation (Priority: P2)

An extension that follows the host's colours receives the neutral surfaces under the layer's names, as before, but
the host no longer translates old names on the way out.

**Why this priority**: The shim exists only because the names differed; the point of the rename is that it can go.

**Independent Test**: The token map sent to an extension has the same entries and values as before the change; the
host's code holds no table that renames neutral tokens.

**Acceptance Scenarios**:

1. **Given** an extension frame that follows the host, **When** the host sends its map, **Then** the entries are
   `muted`, `hover`, `sidebar-hover` and the others of spec 108, with values equal to those the host paints.
2. **Given** the neutral `secondary` of the old theme, **When** the map is built, **Then** no brand `secondary` is
   sent as a grey.

---

### User Story 4 - The check keeps the old names out (Priority: P2)

A developer who adds `bg-accent` or `bg-secondary` for a hover state gets a finding from the repository's design check
instead of a silent wrong colour, and the check is part of the checks every change runs.

**Why this priority**: Without it the old names creep back in, because they still look right.

**Independent Test**: Add `hover:bg-accent` to a component and run the check: one finding with file and line. Remove
it: no finding.

**Acceptance Scenarios**:

1. **Given** the migration finished, **When** the check runs on `src/`, **Then** it reports no old neutral use and
   exits with 0.
2. **Given** a new use of an old name, **When** the check runs, **Then** it fails with the place and the name.

---

### Edge Cases

- A class that is built from parts (`` `bg-${name}` ``) or kept in a string table is not found by a text search; the
  check's finding list and a read of the places that choose a colour class dynamically cover it.
- A component of the layer used by the host (`Shadcn*`, `Ui*`) brings its own classes in the new names; the host must
  not paint its own `bg-secondary` next to it with the old meaning (the same mistake in a new place).
- An element that really wants the **brand** secondary (a badge, the end of a gradient) must keep `secondary`; the
  rename only touches the neutral uses, found by their meaning, not by a blind replace of the word.
- The stored appearance of an existing vault and the settings in other vaults are untouched by the change; only names
  in code move.
- The 22 colour literals the check lists are not renamed; they are not part of this change.
- Tests and fixtures that contain the old names on purpose (the check's own fixtures, the appearance tests) are
  updated to the new names or declared as exceptions with a reason.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: haex-vault MUST use the shared UI layer's release that carries the renamed neutral tokens (step 1), and
  its own stylesheet MUST NOT declare a colour, spacing, radius or type value the layer already provides. What the
  host adds itself stays and is named in the plan.
- **FR-002**: Every neutral use of the old names in the host's source (`src/`) MUST be moved to the new names:
  neutral `secondary` to `muted`, `accent` to `hover`, `sidebar-accent` to `sidebar-hover`, and their foreground
  tokens in step. A use that wants the brand `secondary` MUST stay `secondary`.
- **FR-003**: With the default appearance and with any appearance the person can choose today, both colour schemes
  MUST show the same neutral colours as before the change (SC-001).
- **FR-004**: The appearance code MUST name the tokens its "component" and "text" controls drive with the new
  names (`muted`, `hover`, `sidebar-hover` and their foregrounds), and MUST NOT write to a brand role it does not
  derive (`secondary`, `tertiary`).
- **FR-005**: The stored appearance (the data a vault keeps) MUST stay valid and unchanged; no migration of stored
  data is needed or done.
- **FR-006**: The map sent to extensions (spec 108) MUST keep the same entries and values; the table that renames old
  names on the way out MUST be removed, because the source names are the new ones.
- **FR-007**: The repository MUST hold a design check configuration for the host, the check MUST run with the
  other checks of the repository, and it MUST pass at the end of this change. The check lists old neutral names only
  while its migration flag is on, so the flag MUST stay on after the rename; it is turned off in the change that first
  uses the brand `secondary` in the host (step 3b), because until then no legitimate `secondary` exists for the check
  to confuse with an old one. With the flag off an old name would paint nothing and nobody would be told.
- **FR-008**: The host's check configuration MUST silence the colour rules (literals, palette classes, arbitrary
  colours) for the host's source with one exception that names those rules and gives the reason (decided in a
  follow-up), and MUST NOT silence the rule for the old neutral names. The 22 literals stay as they are in this
  change. When the follow-up has moved or excepted them, the exception silences nothing and the check says so, which
  is the reminder to remove it.
- **FR-009**: Existing tests of the appearance code, of the token map and of the screens that used the old names
  MUST be moved to the new names and pass.
- **FR-010**: The rename MUST land in one change set, so no state of the main branch mixes the old and the new
  meaning.

### Key Entities

- **Neutral token**: A colour name for a quiet surface, a hovered row or a border (`muted`, `hover`, `sidebar-hover`,
  `border`, `input`, the foregrounds); never a brand role.
- **Brand role**: `primary`, `secondary`, `tertiary` (with foregrounds); chosen by the person, never used for a
  quiet surface.
- **Old neutral use**: A class or variable that meant a neutral grey under the name `secondary`, `accent` or
  `sidebar-accent`.
- **Design check**: The layer's script that lists colour literals, palette classes and, in migration mode, old neutral
  uses; configured per repository.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: For every neutral token read before (the list of tasks T002, light and dark, default and one tinted
  appearance), the painted colour after the change is equal under the new name; zero differences.
- **SC-002**: The design check in migration mode reports zero old neutral uses in `src/` (from 40 in 25 files today),
  and the flag stays on (FR-007).
- **SC-003**: A person opening each of the five screens that used the old names most (chat list, file list, dock,
  launcher, a menu) sees the same hover and selected state as before, in both schemes (checked by eye once and by the
  painted values in the end to end rig).
- **SC-004**: The token map sent to an extension is entry for entry equal to the one sent before; the host's code
  holds no rename table for neutral tokens.
- **SC-005**: A deliberately added old name in one file is reported by the check with file and line, and the check runs
  with the other checks of every change (a step of the CI workflow).
- **SC-006**: No stored appearance of an existing vault needs a change: opening a vault created before the change
  shows the same appearance.

## Assumptions

- The layer's release of step 1 exists and is the pin to move to; the plan names the exact revision. The release was
  verified on the layer's side (spec 107 quickstart parts 2 to 6).
- The seven appearance controls (step 3b) and the extension migration (step 4) follow in their own specs; until step
  3b the brand `secondary` and `tertiary` are not derived by the host and keep the layer's defaults.
- The 22 colour literals are outside this change (FR-008). Where the layer's script is run from (installed as a pinned
  development dependency, or read from the layer's clone the build already fetches) is a plan decision.
- The neutral values are equal today: the old neutral `secondary`, `muted` and `accent` have the same value in the
  light and the dark defaults, and the layer's `muted` equals its `hover` (tested in step 1). Under a tint of the
  "component" control they are set from the same source, so renaming does not change what is painted; SC-001 proves it.
- The host's own appearance model keeps its five controls and their stored names (`accent`, `window`, `container`,
  `component`, `text`); only the CSS tokens they drive are named in the new way. Whether the control called `accent`
  keeps its name in the settings is a step 3b question.
- No change to the Rust side, the extension context or the SDK; the map of spec 108 is the interface and stays.
