# Feature Specification: The appearance gets the brand colours secondary and tertiary (design system, step 3b)

**Feature Branch**: `feat/appearance-seven-controls`

**Created**: 2026-12-08

**Status**: Implemented (check by eye T033 open)

**Input**: User description (operator, 2026-12-08): design system step 3b. The appearance gets two more colours the
person can choose, `secondary` and `tertiary` (seven controls instead of five), with the derived tokens `secondary`,
`secondary-foreground`, `tertiary`, `tertiary-foreground`; the control now called `accent` is renamed `primary`; the
defaults and presets follow decision 6 of the design; a stored appearance with `accent` is read as `primary`
(nothing is lost, the file format of spec 035 stays readable, an export writes the new name); the settings page shows
the two new controls and the renamed one with German and English names; the stylesheet maps what the layer does not
provide; the token map sent to extensions now also carries `secondary` and `tertiary`; then the host's design check
runs with its migration flag off and stays at zero findings. Out of scope: the migration of the extensions (step 4),
the colour literals the check lists unless the design decides them, any setting beyond the two controls and the rename.
The design is
[`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md) ("Colour roles
and tokens", "Runtime changes", "Rollout" step 3); step 3a is [spec 115](../115-neutral-token-rename/spec.md), the
appearance settings are [spec 035](../035-appearance-and-fields/spec.md), the map for extensions is
[spec 108](../108-extension-host-tokens/spec.md).

## Background

The design system has three brand colours, `primary`, `secondary` and `tertiary`, each with a text colour that is
readable on it, and all three are meant to be chosen by the person (design decision 4). haex-vault lets the person
choose only one of them: the control called "accent" sets `primary` and the focus ring. `secondary` and `tertiary`
exist in the shared UI layer with their defaults (Fuchsia and gold, decision 6) but the host never derives them, so a
person cannot change them, and extensions get no value for them from the host.

Step 3a (spec 115) moved the host to the layer's neutral names and left exactly these things for this step: the two
controls, the name of the first control, the sending of the two roles to extensions, and the end of the migration mode
of the design check. The wordmark on the start page still takes its gradient from two host-only variables
(`brand-from`, `brand-to`) that hold the same Sky and Fuchsia; the design replaces them with `primary` and
`secondary`, so the wordmark follows the person's colours.

## Clarifications

### Session 2026-12-08

- Q: What happens to the version of the stored appearance and of the file when the control is renamed and two are
  added? → A: Option B. The version is raised to 2; only the new shape is written (stored and exported); version 1 is
  still read: its `accent` becomes `primary` and `secondary` and `tertiary` get their defaults. A file or stored value
  of an unknown version is handled as today (file: refused with the cause `version`; stored: default).

- Q: What guards against the old neutral names once the migration flag is off? → A: Option B. The flag goes off (with
  it on, the check reports the brand `to-secondary` of the wordmark gradient as an old neutral use, so the host could not
  use the brand role at all). A small host check, run as part of `pnpm check:design` next to the layer's check, reports
  the three old class names (`bg-accent`, `text-accent-foreground`, `sidebar-accent` and their variants such as
  `hover:bg-accent`) in `src/` with file and line and leaves `secondary` alone.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - The person chooses secondary and tertiary (Priority: P1)

In the appearance settings the person sees three colour rows for the brand roles, named "Primary colour",
"Secondary colour" and "Tertiary colour" (the first used to be called "Accent colour"). Choosing a preset or a custom
colour in a row changes every place that uses that role at once, in the light and the dark scheme, without a restart;
the text on that colour stays readable.

**Why this priority**: This is the point of the step; without it the two roles stay fixed.

**Independent Test**: Open the appearance settings, choose another preset for each of the three roles, and read the
painted values of the role and of its text colour in both schemes; each follows the choice and the text pair keeps at
least 4.5:1 contrast.

**Acceptance Scenarios**:

1. **Given** the default appearance, **When** the person opens the appearance settings, **Then** three brand rows are
   shown (primary Sky, secondary Fuchsia, tertiary gold selected) next to the four rows that were there before.
2. **Given** the settings page, **When** the person chooses another preset for the secondary role, **Then** the
   secondary colour changes at once everywhere, and the primary and the tertiary do not change.
3. **Given** a custom colour that is too light or too dark to carry its text, **When** the person chooses it, **Then**
   the colour is adjusted in lightness (as for the primary today) so that its text colour stays readable, and the page
   says it was adjusted.
4. **Given** a changed secondary colour, **When** the person switches the colour scheme, **Then** the secondary has a
   scheme-appropriate lightness and the text on it stays readable in both.

---

### User Story 2 - Nothing else changes, and stored choices survive (Priority: P1)

A person with a vault from before this change sees the same screens as before, in both schemes, and keeps their
chosen primary colour, tints and window hint. The two new roles show the layer's default colours (Fuchsia and gold)
until the person changes them.

**Why this priority**: A rename that loses a person's colour choice is a regression.

**Independent Test**: Store an appearance in the old shape (a field `accent` with a chosen colour), open the vault,
and read the painted primary: it is the stored colour. Read every token other than `secondary`, `tertiary` and their
text colours at the default and at a tinted appearance, before and after: equal.

**Acceptance Scenarios**:

1. **Given** a vault whose stored appearance has `accent` set to Blue, **When** it is opened after the change,
   **Then** the primary colour is Blue and the settings page shows Blue selected in the primary row.
2. **Given** the default appearance, **When** the app is open in either scheme, **Then** the painted `secondary` and
   `tertiary` and their text colours are equal to the layer's own defaults, and every other token is equal to what it
   was before the change.
3. **Given** a stored appearance in the old shape, **When** the person changes any colour and the appearance is stored
   again, **Then** it is stored in the new shape and nothing the person had chosen is lost.

---

### User Story 3 - Files of the old and the new shape (Priority: P2)

The person can export the appearance to a file and import a file. A file exported before this change can still be
imported; a file exported after carries the new names and the two new colours.

**Why this priority**: Files are how a person moves a look between vaults; breaking old files without a word would be
a silent loss.

**Independent Test**: Import a file exported by the build before this change and one exported after; both give the
expected appearance; a damaged file is refused completely with its cause, as in spec 035.

**Acceptance Scenarios**:

1. **Given** a file written before this change, **When** it is imported, **Then** its accent becomes the primary
   colour, the other colours are taken as they are, and secondary and tertiary get their defaults.
2. **Given** an exported file, **When** it is read, **Then** it names the roles `primary`, `secondary` and `tertiary`
   and holds no field called `accent`.
3. **Given** a file with an invalid value in the new fields, **When** it is imported, **Then** the whole file is
   refused with the cause and nothing is changed.

---

### User Story 4 - Extensions receive the two brand roles (Priority: P2)

An extension that opens in the host gets the values of `secondary` and `tertiary` and their text colours together with
the other colours, in the scheme on screen, and they change when the person changes them.

**Why this priority**: The design wants the extensions to follow the person's three colours; step 4 needs the data.

**Independent Test**: With the default and with a changed secondary colour, read the map an extension frame receives:
it holds the four new entries with the values painted on the host's own page, and the other entries are unchanged.

**Acceptance Scenarios**:

1. **Given** an open extension, **When** the person changes the tertiary colour, **Then** the frame's `--tertiary`
   changes to the host's value, and no other entry changes.
2. **Given** the default appearance, **When** an extension reads its map, **Then** `secondary` and `tertiary` are the
   layer's defaults and the map still holds only colour values (spec 108).

---

### User Story 5 - The wordmark and the check follow the roles (Priority: P3)

The wordmark gradient on the start page runs from the primary to the secondary colour, so it follows the person's
choice; by default it looks as it does now. The design check no longer runs in its migration mode: it stays at zero
findings, and a new use of one of the old neutral names is still reported by a small check of the host.

**Why this priority**: It completes the step; the host-only gradient variables go and the guard no longer depends on
a temporary flag.

**Independent Test**: Run the design check with the migration flag off: zero findings. Add `bg-accent` to a file: the
host's check names it with file and line (FR-011). The wordmark's start and end colours equal the primary and the secondary at the
default appearance.

**Acceptance Scenarios**:

1. **Given** the default appearance, **When** the start page is shown in the light scheme, **Then** the wordmark
   gradient is the same as before; in the dark scheme its end colour is the same and its start colour is the dark
   primary, a step of 0.02 in lightness.
2. **Given** the person changed the primary colour, **When** the start page is shown, **Then** the gradient starts
   with the new primary.
3. **Given** the host's check configuration, **When** `pnpm check:design` runs, **Then** it reports zero findings and the
   host no longer sets the migration flag.
4. **Given** a file with `hover:bg-accent`, **When** `pnpm check:design` runs, **Then** it reports that line and fails;
   a file with `to-secondary` is not reported.

---

### Edge Cases

- A custom colour for a role that cannot be made readable in either direction falls back as the primary's does today
  (lightness first, then chroma), with the same note on the page.
- The role rows use the same list of presets as the primary row, including a neutral grey; a person who chooses grey for
  a brand role gets grey badges, which is their choice.
- Two roles set to the same colour are allowed; nothing keeps them apart.
- A tertiary close to the `warning` colour is allowed; the design keeps the roles apart by rule (status colours are not
  brand accents), not by restricting the choice.
- A stored appearance in which `accent` and `primary` are both present uses `primary` (the newer name wins).
- A stored appearance that is not valid JSON or has an unknown version gives the default, as today; one invalid field
  falls back to its default and the others stay.
- Another device of the same person that still runs the version before this change reads the new stored shape without
  `accent`, so it shows the default primary until it is updated; this is not made to work (the vault has no users on
  mixed versions yet).
- The window hint ("use the accent colour as the active-window hint") keeps its meaning and follows the primary; its
  label says "primary colour" or the colour's new name.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: The appearance MUST have seven colour controls: `primary`, `secondary`, `tertiary`, `window`,
  `container`, `component`, `text`. The control that was called `accent` is called `primary` everywhere the person or the
  code names it.
- **FR-002**: The secondary and tertiary controls MUST each derive two colours for the scheme on screen: the role and its
  text colour (`secondary`, `secondary-foreground`, `tertiary`, `tertiary-foreground`), under the same adjustment rules
  as the primary (readable text, 4.5:1, by lightness first).
- **FR-003**: The default appearance MUST choose Fuchsia for the secondary and gold for the tertiary role (design
  decision 6), with Sky for the primary as today. The presets MUST contain both, with names in German and English.
- **FR-004**: With the default appearance the derived `secondary`, `secondary-foreground`, `tertiary` and
  `tertiary-foreground` MUST equal the layer's own default values in both schemes, and every other derived token MUST
  equal its value before this change.
- **FR-005**: A stored appearance in the old shape (the field `accent`, without the new fields) MUST be read as the
  primary colour plus the defaults of the new roles, and MUST be stored in the new shape (version 2) the next time it
  is saved. No chosen colour is lost.
- **FR-006**: An appearance file written before this change (version 1) MUST still be importable and give the same
  primary colour; an exported file is version 2, uses the new names and MUST NOT contain `accent`. Import stays all or nothing with a named
  cause (spec 035, FR-021).
- **FR-007**: The appearance settings MUST show a row for each of the three roles with a preset list and a custom
  colour, labelled in German ("Primärfarbe", "Sekundärfarbe", "Tertiärfarbe") and English ("Primary colour",
  "Secondary colour", "Tertiary colour"); a change applies at once and is
  stored.
- **FR-008**: The window hint and every text that names the old control MUST use the new name.
- **FR-009**: The token map sent to extensions MUST carry `secondary`, `secondary-foreground`, `tertiary` and
  `tertiary-foreground` with the values derived for the scheme on screen, and MUST still hold colour values only
  (spec 108, FR-017). The list of names the host may send is unchanged because it already contains them.
- **FR-010**: The two host-only gradient variables for the wordmark MUST be removed and the wordmark MUST take its
  gradient from `primary` to `secondary`; at the default appearance it MUST look as before, except that the start colour in the dark scheme becomes the dark
  primary (`oklch(0.7 0.153 237)`) where the host-only variable held `oklch(0.72 0.16 237)`: a small change the
  design accepts when it replaces the variables by the roles (decided in the plan, research D6).
- **FR-011**: The host's design check MUST run with the migration flag off and report zero findings. A second, small
  check of the host MUST report every use of the old neutral class names `bg-accent`, `text-accent-foreground` and
  `sidebar-accent` (with their `-foreground`, variant and opacity forms) in `src/` with file and line, MUST NOT report
  the brand `secondary` or `tertiary`, and MUST run with the layer's check as part of `pnpm check:design`, so the CI
  step of spec 115 covers both.
- **FR-012**: The 22 colour literals stay under their exception with its reason (spec 115, FR-008) unless the design
  decides them; this change adds no new literal and no new palette class.
- **FR-013**: The contrast and gamut rules of the appearance code MUST be tested for the two new roles over every
  preset and for custom colours in both schemes, as they are for the primary (the existing matrix check).
- **FR-014**: No change to Rust code, the extension SDK or the extensions themselves (step 4). The generated snapshot of the
  action catalog that the model evaluation reads (`src-tauri/src/chat/eval/tools.json`) is regenerated, because the action
  `settings.appearance.set` takes the new names.

### Key Entities

- **Brand role**: One of `primary`, `secondary`, `tertiary`; chosen by the person with a preset or a custom colour;
  derived into the role colour and its text colour for the scheme on screen.
- **Appearance**: The person's seven colour choices plus the window hint, stored in the vault and exportable to a file.
- **Appearance file**: The exported text of an appearance and the colour scheme, versioned, read all or nothing.
- **Token map for extensions**: The names and values of the colours the host sends to each extension frame.
- **Design check**: The layer's script, configured by the host; lists colour literals, palette classes and old neutral
  names.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: For every token other than `secondary`, `tertiary` and their text colours, the painted value after the
  change equals the value before, in both schemes, at the default and at a tinted appearance (zero differences).
- **SC-002**: At the default appearance the four new tokens equal the layer's defaults in both schemes (zero
  differences), and for every preset of the two new rows and for custom colours the text pair has at least 4.5:1
  contrast in both schemes.
- **SC-003**: A vault stored before the change opens with the same primary colour, tints and hint; none of the
  person's choices is lost (tested with a stored value and with an exported file of the old shape).
- **SC-004**: A change of any of the three brand roles in the settings is visible on screen and in an open extension
  frame within one second, without a restart (the end to end rig waits at most one second for it).
- **SC-005**: The map an extension receives holds exactly the old entries plus the four new ones, with the values the
  host paints.
- **SC-006**: `pnpm check:design` reports zero findings with the migration flag off; a deliberately added `bg-accent`
  is reported with file and line and a `to-secondary` is not.
- **SC-007**: The wordmark gradient at the default appearance is equal to before in the light scheme and in its end
  colour in the dark scheme (its dark start is the dark primary, which differs by 0.02 in lightness); it follows a changed primary and a changed secondary.

## Assumptions

- Spec 115 is merged (it is, PR #1320): the host uses the layer's names and pin, and the appearance derives no token
  called `secondary`, `accent` or `sidebar-accent` for neutral surfaces.
- Design decision 10 ("no backward compatibility, old names replaced, not aliased") is about class and token names in
  code; it does not forbid reading the person's stored colour choice, which this spec keeps (FR-005, FR-006).
- The presets for the two new roles are the primary's list plus `fuchsia` (hue 322) and `gold` (hue 90); no separate
  list for each role. Whether `gold` replaces `yellow` or sits next to it is a plan question.
- The text colours of the two roles are chosen by contrast like the primary's (the layer's defaults are near black on
  both); they are not separate controls.
- The role controls do not drive further tokens (no sidebar variant of secondary or tertiary).
- The appearance is device-independent vault data; no migration job is needed, the old shape is read and rewritten on
  the next save.
- Open pull requests that split large files do not touch the appearance code; only the language files are changed by
  other pull requests, in other sections.
