# Feature Specification: One design system for haex-vault and the haextensions (the UI layer)

**Feature Branch**: `docs/design-system`

**Created**: 2026-12-03

**Status**: Implemented (manual T053 open)

**Input**: User description (operator, 2026-12-03), translated: define a design system for haex-vault and the
haextensions so that everything looks the same in the future. First step: the haex-ui layer
(`haextension/packages/haex-ui`) gets the shared tokens (the brand roles primary, secondary and tertiary with their
`-foreground`; the neutral rename of the old shadcn `secondary` to `muted` and of `accent` to `hover`, `sidebar-accent`
to `sidebar-hover` included; spacing, radius, type scale, compact mode below 768 px), a `DESIGN.md` that names the
tokens without repeating their values, the plugin that applies host-sent token values to the extension's `<html>`, and
a `pnpm check:design` script. The later steps (the host and the SDK send the tokens, holzi migrates with seven
appearance controls, the extensions migrate) are not part of this spec, but its interfaces must fit them. The agreed
design is [`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md).
Builds on spec 035 (appearance and fields) and on the incremental alignment with haex-vault 2.x's look (#299, #302,
#303).

## Background

The look of haex-vault is spread over two places. holzi (haex-vault itself) carries its tokens locally in
`src/assets/css/tailwind.css`: the sky palette, spacing of `0.275rem`, the radius, the type scale of the compact mode,
the touch sizes below 768 px. The haextensions of ours inherit only the base theme of the haex-ui layer, which is
neutral grey with a teal primary, and then set a primary of their own: violet in notes, draw and image, teal in code
and mail, blue in puzzle, green in tetris, pink in unicorn. So a person who moves from haex-vault to an extension sees
two different products, and a new extension has to decide on its own what its colours and sizes are.

Two more facts shape the work:

- **The user can change the colours at runtime** (spec 035). The appearance settings set the theme's variables on the
  host's `<html>`; the utilities read the variables in the browser, so a change applies at once. A colour written
  into a class or a stylesheet as a fixed value would miss such a change.
- **An extension is a sandboxed frame with its own document.** The variables of the host do not reach it, and the host
  tells it only the colour scheme and the language today. The colours of the user never arrive. A later step adds the
  token names and values to what the host tells an extension; this spec defines what the layer does with them.

The shadcn names `secondary` and `accent` are in use as neutral surfaces (chips, secondary button, hover, selected
row) in about a hundred files of the layer, of holzi and of the extensions. In the default appearance `secondary`,
`muted` and `accent` hold the same value in both colour schemes, and the appearance's "component" tint sets them
together, so the neutral meaning can go into `muted` and a new `hover` without a loss.

## Clarifications

### Session 2026-12-03 (operator)

- Q: Where does the system live? → A: In the haex-ui layer: tokens, `DESIGN.md` and the plugin. holzi and the
  extensions inherit it.
- Q: Does an Open Design package or a spaex atom come into play? → A: No dependency on Open Design; only the nine-section
  shape of a `DESIGN.md` is borrowed. A spaex atom (a short pointer "read `DESIGN.md` before UI changes") comes later,
  if the `DESIGN.md` proves useful.
- Q: How far does the first step go? → A: Tokens, `DESIGN.md` and the automatic check, not the tokens alone.
- Q: Which colour roles? → A: Three, `primary`, `secondary` and `tertiary`, each with a `-foreground` chosen by
  contrast; the user can change all three in the appearance settings. Defaults: Sky (hue 237, as now), Fuchsia (as
  haex-vault 2.x and the wordmark gradient), Amber (stage A measured it too close to `warning` and moved it to gold; research R7).
- Q: The shadcn names or `brand-*`? → A: The shadcn names. The neutral tokens that used them are renamed in one pass
  (`secondary` to `muted`, `accent` to `hover`), as the operator wants one clean scheme and holzi has no users yet, so
  nothing is kept as an alias (decision 10 of the design).
- Q: What does an extension receive, and who has to use it? → A: The token names and their current values, next to the
  colour scheme and the language. Using them is up to the extension. Only our own extensions must follow the system;
  the SDK applies nothing by itself.
- Q: What about the per-app accent colours? → A: They go for our tool extensions. Games keep their colours as a
  documented exception.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A new extension looks like haex-vault without styling of its own (Priority: P1)

A person who builds one of our extensions lets the app extend the haex-ui layer and writes no colour, spacing, radius
or type declaration of its own. The extension shows the same palette, the same spacing and radius, the same type scale
and the same touch sizes below 768 px as haex-vault.

**Why this priority**: This is the point of the whole work. Everything else (roles, plugin, check) serves it.

**Independent Test**: Take an extension, remove its own colour overrides, and compare its buttons, fields, cards and
menus with the same components in haex-vault, in the light and the dark scheme and below 768 px. Nothing differs but
the content.

**Acceptance Scenarios**:

1. **Given** an app that extends the layer and has no styling of its own, **When** it shows a button, a field, a card,
   a menu and a sidebar, **Then** their colours, spacing, radius and type sizes equal those of haex-vault in both
   colour schemes.
2. **Given** that app on a viewport narrower than 768 px, **When** it shows buttons, fields and menu entries, **Then**
   the text steps and touch heights of the compact mode apply without a class on any component.
3. **Given** the layer without any app-side override, **When** the default appearance applies, **Then** the primary is
   Sky, the secondary Fuchsia and the tertiary a gold.

---

### User Story 2 - Three brand roles that stay separate from the neutral surfaces (Priority: P1)

The theme knows three brand roles, `primary`, `secondary` and `tertiary`, each with a `-foreground` that stays readable
on it. Hover, selected rows, chips and the secondary button no longer use the brand names; they use `hover` and
`muted`. A colour a component takes from a role changes whenever that role's value changes at runtime.

**Why this priority**: Without the separation a coloured `secondary` would turn every hover row and chip coloured, and
without runtime reach the user's colour choice would miss parts of the interface.

**Independent Test**: In a running app set a new value for each role on `<html>` and check that every use follows it
and that the neutral surfaces stay neutral.

**Acceptance Scenarios**:

1. **Given** a component that uses a role, **When** the value of the role's variable is changed on `<html>` at runtime,
   **Then** the component shows the new colour at once, without a reload or a build.
2. **Given** a hover row, a selected row, a chip and a secondary button, **When** the roles are set to strong colours,
   **Then** these stay neutral (`hover`, `muted`).
3. **Given** a role and its `-foreground`, **When** the role has the default value or any value the host derives, **Then**
   the pair keeps the readable contrast the appearance settings already guarantee for the primary.
4. **Given** the layer's components, **When** the theme is searched for the old neutral meaning, **Then** no component
   of the layer uses `secondary` or `accent` as a neutral surface any more.

---

### User Story 3 - An extension shows the colours the user chose (Priority: P2)

When the host tells an extension a map of token names and values, the layer applies the values to the extension's
`<html>` at start and again every time the map changes. The extension needs no code of its own for it. An extension
that does not load the layer, or a host that sends no map, still works with the defaults.

**Why this priority**: It makes the user's colour choice reach the extensions. Until a later step sends the map, the
plugin has nothing to apply; it must still be correct and testable with a map of its own.

**Independent Test**: Hand the plugin a map, check the variables on `<html>`, hand it a changed map, check them again;
hand it a map with an unknown name and with an invalid value, and one with nothing.

**Acceptance Scenarios**:

1. **Given** a map of tokens, **When** the layer receives it at start, **Then** every known token is set on `<html>`
   before the first paint of the extension's content where the host's message arrives in time, and without a visible
   jump from the defaults otherwise.
2. **Given** an applied map, **When** a changed map arrives (the user changes a colour or the colour scheme), **Then**
   the extension shows the new values at once.
3. **Given** a map with a name the layer does not know, **When** it is applied, **Then** that entry is ignored and the
   others are applied.
4. **Given** no map at all (an older host), **When** the extension starts, **Then** it shows the defaults of the
   layer, which equal the default appearance.
5. **Given** a map for one colour scheme, **When** the scheme changes, **Then** the values for the new scheme replace
   the old ones completely, so no value of the other scheme stays behind.

---

### User Story 4 - The look is written down in one short document (Priority: P2)

A person (or an agent) who changes the interface opens one `DESIGN.md` in the layer and finds the rules: the colour
roles and what each is for, the neutral surfaces, spacing, radius, type, sizes, the compact mode, the components'
rules, and do and don't. The document names tokens and does not repeat their values.

**Why this priority**: The look exists only as code today; it is derived anew each time. A document without values
cannot drift from the theme.

**Independent Test**: Read the document and answer without opening the CSS: which token is for a main action, which
for a hover row, which for a hint; where an exception for a colour is declared.

**Acceptance Scenarios**:

1. **Given** the `DESIGN.md`, **When** a person looks for the use of each brand role, **Then** each role has a stated
   purpose and a named do and don't.
2. **Given** the `DESIGN.md` and the theme, **When** a value in the theme changes, **Then** no sentence of the document
   becomes wrong, as the document names tokens only.
3. **Given** the `DESIGN.md`, **When** a person wants to use a status colour as a brand accent or the reverse, **Then**
   the document says not to, and why (the tertiary is warm like `warning`).

---

### User Story 5 - Deviations are found by a check (Priority: P2)

`pnpm check:design` reads the sources of one repository and reports every place that would not follow a runtime colour
change or that still has the old neutral meaning. It lists each finding with its file and line. A place that is allowed
to deviate (a game, a drawing or image tool) is on an exception list with a reason. A repository without findings
passes.

**Why this priority**: Without the check the consistency erodes with the next component somebody writes. It also
catches the places a one-pass rename misses.

**Independent Test**: Plant one violation of each kind in a copy of a repository and run the check: every one is
reported; remove them and the check passes; list one as an exception with a reason and it passes, without a reason it
does not.

**Acceptance Scenarios**:

1. **Given** a colour literal (`#…`, `rgb()`, `hsl()`, `oklch()`) in a component, a script or a stylesheet outside the
   theme, **When** the check runs, **Then** it reports file and line.
2. **Given** a Tailwind palette colour class (`bg-blue-500`) or an arbitrary colour value (`bg-[#…]`), **When** the
   check runs, **Then** it reports it.
3. **Given** a class of the old neutral meaning (a neutral `-secondary` or `-accent`) while the migration is not done,
   **When** the check runs, **Then** it reports it.
4. **Given** the names of the tokens a host may send and the tokens of the theme, **When** the check runs, **Then**
   a name on one side that is missing on the other is reported.
5. **Given** an exception without a reason, or one that points at a file that no longer has the finding, **When** the
   check runs, **Then** it reports the exception itself.
6. **Given** a repository without findings, **When** the check runs, **Then** it ends with success and a short
   summary, and it can run beside the other `check:*` scripts without DOM globals.

---

### Edge Cases

- A map arrives before the layer's plugin has started, or twice in a row with the same content: the result is the same
  as for one map, and no flicker appears.
- A value in the map is not a valid colour: that entry is ignored, the previous value stays, the others apply.
- The map holds a token for the light scheme while the extension shows the dark one: the host decides which scheme's
  values it sends, so the layer applies what it gets and never mixes two maps.
- An extension sets its own `--primary` on purpose (a game): the check accepts it only as a listed exception.
- A colour literal inside a theme file, a test fixture, a generated file or a vendored library: the check skips the
  theme, and the exception list can name a path or a pattern for the others.
- A drawing or image tool needs real colours (the picture the user makes): they are data, not interface; the exception
  list covers them with a reason.
- A component uses `secondary` in its new meaning right next to one that still has the old: until the migration of a
  repository is complete the old one cannot be told from a new use by name alone; the check lists every neutral use of
  the two names so that each is looked at once.
- The compact mode must not make a deliberately dense control (a tiny icon button) unusable: the opt-out class of the
  compact mode stays.
- The layer is pinned by commit in the apps that use it: a change of a token name needs the apps to move to the new
  pin together, which the rollout (step order of the design) provides.

## Requirements _(mandatory)_

### Functional Requirements

**Tokens and roles**

- **FR-001**: The layer's theme MUST define the brand roles `primary`, `secondary` and `tertiary`, each with a
  `-foreground`, usable as utility classes for background, text, border and ring.
- **FR-002**: The default values MUST be Sky (hue 237) for `primary`, Fuchsia for `secondary` and a gold for `tertiary` (Amber was too close to `warning`, research R7),
  in the light and the dark scheme, each `-foreground` with readable contrast.
- **FR-003**: The neutral surfaces MUST be `muted` (chips, secondary button, quiet backgrounds) and `hover` (hover and
  selected rows), each with a `-foreground`, and `sidebar-hover` with its `-foreground` for the sidebar. The tokens
  `secondary` and `accent` MUST NOT mean a neutral surface any more, and `accent` as a name MUST NOT remain.
- **FR-004**: `border`, `input`, `card`, `popover`, `background`, `foreground`, `ring`, the status colours and the
  chart colours MUST keep their names and meaning.
- **FR-005**: The wordmark gradient MUST use `primary` and `secondary`; the separate `brand-from` and `brand-to` tokens
  MUST go.
- **FR-006**: Every colour token MUST be read by the utilities from a variable at runtime, so that a change of the
  variable on `<html>` changes every use without a build; no token MUST be fixed into a class or a stylesheet.

**Shared non-colour tokens**

- **FR-007**: The layer MUST hold the spacing unit (`0.275rem`), the radius (`0.625rem`) with its derived steps, the
  type scale that holzi carries locally today, so that an app that extends the layer gets them without a declaration of
  its own. The heading sizes and the monospace stack of holzi's `tailwind.css` style only holzi's own chat markdown;
  they stay in holzi, and the layer keeps Tailwind's defaults for both until a component of the layer needs them.
- **FR-008**: Below 768 px the layer MUST apply the compact mode as holzi has it: one step larger text, a least touch
  height for every plain button, the larger sizes of the layer's controls, and menu and list entries as tall as the
  buttons; a control that a caller gave a size of its own, and one with the opt-out class, MUST stay as it was.
- **FR-009**: After the move the values of these tokens MUST be defined in one place only; holzi's local copy goes in
  the holzi step, and the layer MUST NOT depend on holzi.

**The plugin**

- **FR-010**: The layer MUST offer a plugin that applies a map of token names and values to the extension's `<html>` at
  start and on every change of the map, and an extension that extends the layer MUST get it without code of its own.
- **FR-011**: The plugin MUST apply only names the layer knows, ignore others and invalid values without an error to
  the person, and never remove a value it has not set itself.
- **FR-012**: With no map the plugin MUST leave the defaults of the layer in place. The defaults MUST equal the default
  appearance, so that there is no visible colour jump when the first map arrives.
- **FR-013**: A new map MUST replace the values of the previous map completely: a name that is not in the new map and
  that the plugin had set is returned to the default.
- **FR-014**: The plugin MUST NOT read or write anything but the variables on `<html>`, and the layer MUST NOT apply
  anything by itself without a map: whether an extension uses the layer at all is its own choice.

**The interface to the later steps**

- **FR-015**: The layer MUST publish the list of the token names a host may send (the names of the colour roles and
  surfaces the appearance settings control). The host's step takes its list from it, and a test (FR-021) keeps the
  two equal.
- **FR-016**: The shape the plugin accepts MUST be the shape the host sends later: a flat map of CSS variable name to
  CSS colour value for one colour scheme, plus the colour scheme itself, which the extension already receives.

**`DESIGN.md`**

- **FR-017**: The layer MUST hold a `DESIGN.md` with the nine sections of the design (atmosphere, colour roles,
  typography, components, layout, depth, do and don't, responsive behaviour, agent guide). It MUST name tokens and
  MUST NOT repeat values that live in the theme.
- **FR-018**: The `DESIGN.md` MUST say what each brand role is for, that status colours are never used as brand
  accents (and the reverse), what the neutral surfaces are for, how the compact mode works, how an exception to the
  check is declared, and that a missing building block is added to the layer first and then used everywhere.

**The check**

- **FR-019**: `pnpm check:design` MUST report colour literals, Tailwind palette colours and arbitrary colour values in
  sources outside the theme, with file and line, and exit non-zero when it finds any.
- **FR-020**: While a repository's migration is open the check MUST also list every neutral use of the old names
  `secondary` and `accent` (class and variable), so that each is converted or confirmed once.
- **FR-021**: The check MUST compare the list of FR-015 with the tokens of the theme in both directions and report a
  name that is on only one side.
- **FR-022**: Exceptions MUST be declared in one list, each with a path or pattern and a reason; the check MUST report an
  exception with no reason and an exception that matches nothing any more.
- **FR-023**: The check MUST run in each repository that uses the layer (holzi and haextension) from one shared
  implementation of the layer, as a plain script that works beside the other `check:*` scripts, without DOM globals.
- **FR-024**: The check MUST be testable on its own: it has tests with sources that contain one violation of each
  kind and sources that contain none.

### Key Entities

- **Token**: A named variable of the theme (a colour, the spacing unit, the radius, a type step) that the utilities
  read at runtime.
- **Brand role**: One of `primary`, `secondary`, `tertiary`; a colour the user may change, with its `-foreground`.
- **Neutral surface**: A quiet background that is not a brand colour: `muted`, `hover`, `sidebar-hover`, and the
  existing `card`, `popover`, `background`, `border`, `input`.
- **Token map**: What a host tells an extension: CSS variable name to colour value for the current colour scheme.
- **Exception**: A declared, justified place where a colour is allowed outside the theme.
- **`DESIGN.md`**: The rules of the look, in words, naming tokens.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: An app that extends the layer and has no colour, spacing, radius or type declaration of its own matches
  haex-vault in all of these: palette, spacing, radius, type scale and touch sizes (checked in the light and the dark
  scheme and below 768 px with the same screens side by side).
- **SC-002**: A change of any brand role at runtime is visible in every component of the layer in the same frame; no
  component keeps the old colour.
- **SC-003**: With the roles set to strong colours, 100 % of hover rows, selected rows, chips and secondary buttons of
  the layer stay neutral.
- **SC-004**: The plugin applies a map of every known token within one frame of receiving it, and a map of unknown or
  invalid entries leaves the extension without an error.
- **SC-005**: The check finds 100 % of the planted violations of each kind in its tests and reports nothing on
  sources without violations; it completes on the largest repository in under 30 seconds.
- **SC-006**: A person who has never seen the theme can answer, from the `DESIGN.md` alone, which role is for a main
  action, which for a hover row, and how a colour exception is declared.
- **SC-007**: The layer's `DESIGN.md` and theme contain no value in two places: a search for any colour or size value
  of the theme finds it in the theme only.

## Assumptions

- The work for this spec is in the `haextension` repository (the layer lives in `packages/haex-ui`); holzi pins the
  layer by commit. The spec lives in holzi, as the other specs of haex-vault do, and the layer's commits cite it as
  `haex-space/haex-vault@<sha>:specs/107-design-system-tokens/spec.md`.
- The values of the neutral surfaces in the default appearance are equal for `secondary`, `muted` and `accent` in
  both colour schemes (read in holzi's `tailwind.css`), and the appearance's "component" tint sets them together, so
  merging the neutral `secondary` into `muted` and renaming `accent` to `hover` loses nothing. A tint that sets them to
  different values would have to be checked in the holzi step.
- The tertiary default (gold) is warm like `warning`, kept at a measured distance; the two roles stay apart by use and by the rules of the
  `DESIGN.md`, not by a technical block.
- The host's step derives contrast and tints once (as spec 035 does) and sends the finished values; the layer does not
  derive anything.
- The runtime mode of an extension that runs in a native window instead of a frame receives the same map; this is
  confirmed in the step of the host, not here.
- No backward compatibility: holzi has no users yet, so no alias of an old token name is kept.
- The apps of the layer (holzi, the extensions) move to the renamed tokens in their own steps; until each has moved,
  the check's migration mode (FR-020) is the safety net.
- Out of scope: the SDK's and the host's `tokens` field, the seven appearance controls and the removal of holzi's local
  overrides, the migration of the extensions, a spaex atom, a redesign of any single screen.
