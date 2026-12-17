# Feature Specification: Model picker dialog in the chat composer

**Feature Branch**: `120-model-picker-redesign`
**Created**: 2026-12-16
**Status**: Draft
**Input**: User description: "Chat model picker redesign in the style of T3 Code"
**Builds on**: [031 chat model search](../031-chat-model-search/spec.md), [012 unified model capabilities](../012-unified-model-capabilities/spec.md), [083 agent profiles](../083-agent-profiles/spec.md) (FR-006b), [094 vault CLI tools](../094-vault-cli-tools/spec.md)

## Why

Choosing a model in the chat composer takes three stacked selects in a small popover: model, agent profile, reasoning
effort. The model list is one long grouped list with no way to jump to a provider, no way to keep the few models a
person uses every day within reach, and the effort is hidden in a second select that only makes sense once the model is
known. T3 Code solves the same task with one two-column dialog: providers on the left, models in the middle, the
reasoning levels of the chosen model on the right. This feature gives the chat composer that dialog.

## Clarifications

### Session 2026-12-16

- Q: Does the reasoning panel follow the pointer or arrow focus (a preview of a model that is not yet chosen)? → A: No.
  The panel always shows the levels of the **chosen** model; there is no preview. An earlier draft had one; it is gone,
  with its hover delay and its "choose model and level in one step" rule.
- Q: After a click on a model, does the picker close? → A: No, it stays open so the chosen model's levels can be picked
  right away. It closes with Escape or a click outside. Ctrl+1..5 is the quick-switch path: it chooses and closes.
- Q: Is there a "recently used" order? → A: No. The code knows one last-active model per device, not a list.
- Q: Which levels does the panel show for a model, and which is checked? → A: The levels of the chosen model; the check
  is on the level remembered for that model (vault-wide, per model, as today), "Auto" when none.
- Q: How do rows from different providers differ in a mixed list? → A: In the Favorites view and in search results a small
  provider name sits next to the model name; in a single-provider list it is left out.
- Q: Unstarring in the Favorites view? → A: The row stays, with an empty star, until the picker closes.
- Q: What does an empty Favorites view show? → A: A short hint on how to star a model.

## Decisions (agreed 2026-12-16)

- Scope is **the model picker only**. The configuration of agents in settings (profiles, rights) and the other composer
  controls are not touched.
- The trigger in the composer bar shows the mark of the model's provider, the model name and the effort (amended
  2026-12-17, FR-029; it showed the name, the effort and a chevron).
- Favorites are **vault-wide and synced**, not per device. A favorite that does not exist on a device is hidden there,
  never deleted.
- T3 Code's "Standard / Fast" switch and "Cyber Access" have no counterpart in haex-vault and are not built.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Pick a model and its reasoning level in one picker (Priority: P1)

Mara opens the trigger in the composer bar. The picker shows a rail of providers on the left, the models of the current
selection in the middle with a search field above them, and on the right the reasoning levels of the chosen model. She
clicks a model; it becomes the model of the chat, the picker stays open, and the right panel lists the levels of
that model. She clicks a level; it becomes the effort of the chat. She closes the picker with Escape or by clicking
outside it.

**Why this priority**: This is the whole feature. Everything else makes the picker faster to use.

**Independent Test**: Open the picker in a vault with two providers, pick a model of the second provider, pick a
reasoning level, close the picker, and read the trigger: it shows that model and that level.

**Acceptance Scenarios**:

1. **Given** models of two providers, **When** Mara selects a provider in the rail, **Then** the list shows only that
   provider's models.
2. **Given** the picker is open, **When** Mara clicks a model, **Then** the chat uses that model and the picker stays open.
3. **Given** the chosen model offers reasoning levels, **Then** the right panel lists them with "Auto" first and a check
   mark on the effective one (the level remembered for that model, "Auto" if none). Choosing another model replaces the
   list with that model's levels at once.
4. **Given** the right panel shows levels, **When** Mara clicks a level, **Then** the effort of the chat changes and the
   picker stays open.
5. **Given** a chosen model whose effort is managed by the model itself, or whose capabilities are not known yet, **Then**
   the panel says so instead of listing levels (as the effort select does today, spec 012); a model without any effort
   setting shows no panel. With no model chosen there is no panel content.
6. **Given** a CLI delegate whose tool is not installed in the vault, **When** Mara clicks it, **Then** the settings page
   for installing the tool opens, as today (spec 094), the picker closes, and the chat model does not change.
7. **Given** the active agent profile excludes some models (spec 083), **When** the picker opens, **Then** those models are
   not offered.

---

### User Story 2 - Keep favorite models within reach (Priority: P1)

Mara uses two models all day. She stars them. They appear at the top of every list, in the order she starred them, and
the first five rows carry the shortcuts Ctrl+1 to Ctrl+5. A "Favorites" entry at the top of the rail shows only the
starred models. The stars are the same on her phone vault and her desktop.

**Why this priority**: Favorites and shortcuts are what makes the picker faster than the three selects, and they are the
only new data.

**Independent Test**: Star two models, reopen the picker: both come first, in star order. Press Ctrl+2: the second row's
model is chosen and the picker closes.

**Acceptance Scenarios**:

1. **Given** a model row, **When** Mara moves the pointer over it, **Then** an empty star appears; a starred model shows a
   filled star at all times.
2. **Given** a model row, **When** Mara clicks its star, **Then** the favorite toggles and the model is **not** chosen.
3. **Given** two starred models, **When** the picker opens, **Then** they are the first two rows of an unfiltered list in the
   order they were starred, followed by the remaining models in their usual order.
4. **Given** the "Favorites" entry is selected, **Then** only starred models are listed, all of them, with no "Show more".
5. **Given** the picker is open and the search field is empty, **When** Mara presses Ctrl+3, **Then** the model of the third
   visible row is chosen like a click, but the picker closes afterwards. Fewer than three rows means nothing happens.
6. **Given** the picker is closed, **When** Mara presses Ctrl+1 to Ctrl+5, **Then** the picker does nothing.
7. **Given** a favorite on a second device, **When** the vault has synced, **Then** the star shows there too.
8. **Given** a starred model that does not exist on this device (for example a local model installed elsewhere), **When** the
   picker opens, **Then** it is not listed; starring it again elsewhere or unstarring it from a device that has it still
   works, and it reappears on devices that do have it.

---

### User Story 3 - Find any model fast (Priority: P2)

Mara has many models. The list shows the top five rows of the current selection and a "Show more" below them. She can
type to search across all providers, and she can do everything without the mouse.

**Why this priority**: The picker works without it (US1), but a long list needs a short default view and a search.

**Independent Test**: With more than five models, the picker shows five and "Show more"; "Show more" reveals the rest;
typing a few letters filters all providers' models at once.

**Acceptance Scenarios**:

1. **Given** more than five models in the current selection, **When** the picker opens, **Then** five rows are visible with a
   "Show more" control, and activating it shows the rest.
2. **Given** a non-empty search term, **Then** all matching models of every provider are listed (fuzzy, as in spec 031),
   without "Show more" and without shortcut hints, and the provider rail does not narrow the result.
3. **Given** the picker opens on a device with a hardware keyboard, **Then** the search field has the focus and is empty;
   on a touch device it does not take the focus by itself.
4. **Given** focus in the list, **When** Mara presses the arrow keys, **Then** the focus moves row by row; **Enter** chooses
   the focused model like a click (the picker stays open); **Escape** closes the picker and returns the focus to the
   trigger. Moving the focus or the pointer over rows changes nothing else, in particular not the right panel.
5. **Given** a search without any match, **Then** the picker says so.
6. **Given** the picker opens, **Then** the model in use is marked as chosen and the panel shows its levels from the start.

---

### User Story 4 - Switch the agent profile in the same place (Priority: P3)

The profile select that used to sit in the popover is now in the footer of the picker. It behaves as before: shown only
when more than the "Standard" profile exists, changing it changes the offered models at once.

**Why this priority**: Moving, not new behavior. Without it the profile control would disappear.

**Independent Test**: With two profiles, change the profile in the footer; the model list updates without closing the
picker.

**Acceptance Scenarios**:

1. **Given** more than one profile, **Then** the footer shows the profile select with the active profile.
2. **Given** only the "Standard" profile, **Then** the footer shows no profile select.
3. **Given** a profile change, **Then** models the new profile excludes disappear from the list. The picker does not choose
   another model by itself.

---

### User Story 5 - The same on a small screen (Priority: P3)

On a phone-sized window the picker is a bottom drawer. The providers are a row of chips above the list, the reasoning
levels a section below it, and there are no keyboard shortcuts.

**Why this priority**: The app runs on Android; the drawer exists today for a reason (the on-screen keyboard moves the
trigger and the list, spec 031 and the drawer's own notes).

**Independent Test**: At compact width, open the picker: a drawer appears with chips, list, levels section, and the
profile select; choosing a model works by tap.

**Acceptance Scenarios**:

1. **Given** a compact window, **When** Mara opens the trigger, **Then** a drawer opens, not the two-column dialog.
2. **Given** the drawer, **Then** the provider chips filter the list like the rail, "Favorites" first, and a tap on a
   star toggles the favorite without choosing the model.
3. **Given** a compact window, **Then** no shortcut hints are shown.
4. **Given** the on-screen keyboard opens for the search field, **Then** the drawer stays usable: the list can still be
   tapped.

---

### Edge Cases

- **No models at all.** The picker still opens so its approval mode can be changed; it has no model rows or reasoning
  levels. The "nothing installed" state of the chat page is unchanged.
- **Favorites cannot be read or saved.** A message tells Mara; the picker keeps working without stars (nothing is
  starred, the stars cannot be changed). Choosing a model is never blocked.
- **Two devices star at the same time.** The later change wins, the earlier one can be lost. Accepted and documented; the
  list is short and a lost star costs one click.
- **A starred model disappears for good** (provider removed). It stays in the stored list, invisible, and returns if the
  model does.
- **A provider has no models offered** (all excluded by the profile). It has no entry in the rail.
- **A provider has no known icon.** The rail shows its first letter.
- **The chosen model is excluded while the picker is open** (a profile change). It leaves the list, the chat keeps it
  until another is chosen, and the panel keeps showing its levels.
- **Model load in progress.** The model controls follow today's rule: no change while a load is pending
  (`modelLoadPending`).
- **Search and rail together.** Typing searches everything; clearing the search returns to the rail's selection.
- **Window resized across the compact boundary while the picker is open.** The picker closes and the matching variant can
  be opened again; nothing is half-applied.
- **Ctrl+N conflicts.** A Ctrl+digit chord the browser or system claims is not guaranteed; the click path always works.
- **More than five favorites.** In the unfiltered list only the first five rows are visible and carry shortcuts; the rest
  are behind "Show more". The Favorites view lists all of them: the first five rows carry shortcuts, the rest follow
  without hints.

## Requirements _(mandatory)_

### Functional Requirements

**Picker**

- **FR-001**: Opening the trigger in the composer bar MUST show the model picker: on a regular window a two-column dialog,
  on a compact window a drawer (US5). The trigger's existing test ids (`chat-settings-trigger`, `chat-model-search`) MUST
  stay unchanged; what it shows is FR-029.
- **FR-002**: The picker MUST have a provider rail, a model list with a search field, a reasoning panel, and a footer.
- **FR-003**: The rail MUST list, in this order: "Favorites", one entry per provider that has at least one offered model,
  and an entry that opens the AI settings (providers page). Choosing an entry narrows the list to it.
- **FR-004**: Each provider entry MUST show an icon: a fixed icon for the known vendors (the CLI delegates and the local
  models), the provider's first letter for any other provider.
- **FR-005**: Opening the picker MUST select the provider of the model in use, or the first provider if none is in use;
  the model in use MUST be marked as chosen.

**Models**

- **FR-006**: A model row MUST show the model's name, a favorite star, and, for the first five rows while the search is
  empty on a regular window, its shortcut.
- **FR-006a**: Entries that are no real model (a delegate that is not connected, a delegate whose approvals are not
  verified, a delegate whose tool is not installed) MUST be listed after the real models of their provider, MUST NOT
  carry a star or a shortcut and MUST NOT count toward the five visible rows. The not-installed entry stays clickable
  (it opens the settings, FR-009); the other two stay disabled, as today.
- **FR-007**: The list MUST show five rows and a "Show more" control when there are more; activating it MUST show all rows.
  A non-empty search MUST show every match without "Show more".
- **FR-008**: The order MUST be: favorites in the order they were starred, then the other models in the order the model list
  already has today. The Favorites view MUST list starred models only, without "Show more" and without a limit.
- **FR-009**: Clicking a model (or pressing Enter on it) MUST use the chat's existing model choice (for the open thread
  where there is one) and MUST keep the picker open. A CLI delegate whose tool is not installed MUST instead open the
  settings page that installs it, close the picker and leave the chat's model unchanged (spec 094).
- **FR-009a**: In the Favorites view and in search results, whose rows can come from several providers, a row MUST show
  its provider's name beside the model name; in a list of one provider it MUST NOT. The Favorites view MUST show a short
  hint on how to star a model while nothing is starred.
- **FR-010**: The search MUST be the fuzzy search of spec 031 (provider or model name), empty at every open, and focused
  at open except on touch devices.
- **FR-011**: Models the active agent profile excludes (spec 083) MUST NOT be offered; a profile change in the footer MUST
  update the list at once.

**Reasoning**

- **FR-012**: The reasoning panel MUST show the effort options of the **chosen** model, "Auto" first, with a check mark on
  the effective option (the one remembered for that model, "Auto" if none), using the same option labels as the effort
  select does today. It MUST NOT react to the pointer or the keyboard focus moving over other rows, and MUST switch to
  the new model's levels as soon as another model is chosen.
- **FR-013**: The panel MUST keep the states of spec 012: selectable (options plus Auto), managed (says the model reasons on
  its own), unknown (says capabilities are not known yet), hidden (no panel). One state is added (2026-12-17): none,
  for the models of a vendor that has no effort setting at all (Abacus AI, whose program offers none and whose adapter
  reports none); the panel says the model has no effort setting instead of the misleading "not known yet".
- **FR-014**: Choosing an option MUST use the chat's existing reasoning choice for the chosen model and MUST keep the
  picker open.

**Favorites**

- **FR-015**: A favorite MUST be toggled by its star, without choosing the model. The star MUST be visible on hover and
  keyboard focus of a row, and always when set. A row unstarred in the Favorites view MUST stay, with an empty star,
  until the picker closes.
- **FR-016**: Favorites MUST be stored once per vault and reach every device of the vault through the existing vault
  synchronisation (ADR 0001: vault-wide rows). They MUST be kept as an ordered list of model identifiers.
- **FR-017**: A favorite whose model is not available on this device MUST NOT be listed, and MUST NOT be removed from the
  stored list by being hidden.
- **FR-018**: If favorites cannot be read or written, the picker MUST tell the person and MUST keep working without them;
  choosing a model and a level MUST never depend on favorites. While the list has not been read successfully (the read
  is pending or failed) the stars MUST NOT be changeable, so a write can never replace the stored list with an empty or
  partial one.
- **FR-019**: Simultaneous changes on two devices are resolved by the later write. This limit MUST be stated in the
  feature's documentation.

**Shortcuts and keyboard**

- **FR-020**: While the picker is open on a regular window and the search is empty, Ctrl+1 to Ctrl+5 MUST choose the model of the
  respective visible row and MUST close the picker (the quick-switch path; a click leaves it open, FR-009); a missing row
  MUST do nothing. The shortcuts MUST NOT act while the picker is closed.
- **FR-021**: The arrow keys MUST move the focus through the list, Enter MUST choose the focused model like a click, Escape
  MUST close the picker and return the focus to the trigger. A click outside the picker MUST also close it. Every control
  of the picker MUST be reachable by keyboard.

**Profile**

- **FR-022**: The footer MUST show the active-profile select (spec 083 FR-006b) when there is more than one profile, and
  MUST NOT show it otherwise. The footer also holds the approval mode (FR-028).

**Compact window**

- **FR-023**: On a compact window the picker MUST be a drawer with the providers as a row of chips (Favorites first), the
  list below the search, the reasoning levels as a section below the list, and the profile select at the end. It MUST show
  no shortcut hints and MUST NOT depend on them.
- **FR-024**: The drawer MUST NOT take the focus for the search field by itself (spec 031: the on-screen keyboard would
  shrink the window and move the list under the finger).

**Removals and limits**

- **FR-025**: The three stacked selects of the old popover and drawer are replaced; the effort select exists only as the
  reasoning panel, and the approval control moves into the picker (FR-028). Nothing else in the composer bar changes. The
  "nothing installed" state of the chat page is untouched.
- **FR-026**: With no model offered at all, while the composer is busy or while a model load is pending, the model rows,
  the stars and the reasoning levels MUST NOT be changeable. The picker itself still opens, because the approval mode
  in its footer can be changed at any time (amended 2026-12-17; the trigger used to be inert).
- **FR-027**: The new building blocks MUST be described in `DESIGN.md` (components, states, layout), and the interface MUST be
  built from the shared components it names.

**Approval mode and trigger (amended 2026-12-17)**

- **FR-028**: The footer of the picker MUST hold the approval mode (plan, manual, auto), laid out as in T3 Code: a button
  shows the active mode (icon, name, chevron) and opens a popover above it with one icon per mode, the active one marked,
  a heading, and below the icons the name and a short description of one mode (plan: only reading runs; manual: asks
  before every action; auto: reading and changes run, risky actions still ask). Moving the pointer or the keyboard focus
  over a mode MUST show that mode's name and description without choosing it; leaving it shows the active mode again. A
  click chooses at once and keeps the popover open. The approval control MUST NOT also stay in the composer bar. It stays
  changeable while the composer is busy; it is unavailable only while the mode is being saved or no device is known, as
  the old control was. The approval dialogs (allow, deny, stop) are unchanged.
- **FR-029**: The trigger MUST show the mark of the displayed model's provider (the same mark as the rail), the model
  name and the effort label, without a separator dot and without a chevron; on a narrow composer the mark alone.
  Where the displayed model is not offered, a generic mark stands in.

### Key Entities

- **Provider**: where models come from (a CLI delegate vendor, the local models, an API provider). Has a name, an icon or
  fallback letter, and the models offered through it.
- **Model**: an entry of the picker with an identifier, a display name, its provider, and its effort options.
- **Effort option**: one reasoning level of a model, or "Auto"; at most one is effective.
- **Favorites list**: one ordered list of model identifiers per vault, shared by all its devices.
- **Agent profile**: decides which models are offered (spec 083); chosen in the footer.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A person can switch to a model they starred earlier by opening Favorites and choosing its row, or with one
  shortcut when that model is among the visible rows; this avoids scrolling through the full model list.
- **SC-002**: A person can change the model **and** its reasoning level without closing and reopening the picker: two
  clicks inside one opening.
- **SC-003**: With 30 models across five providers, any single model can be reached in at most three actions (rail,
  "Show more", click) or by typing at most a few letters and one Enter.
- **SC-004**: A star set on one device shows on another device of the vault once the vault has synced, without any further
  action, in every test run of the multi-device check.
- **SC-005**: The picker is fully operable with the keyboard alone on a regular window (open, search, move, choose, set a
  level, star, close) and by touch alone on a compact window.
- **SC-006**: When favorites fail to load or save, a person can still choose a model and a level in every test run.
- **SC-007**: The picker's order, "Show more" limit and shortcut mapping are verified by an automated check that needs no
  browser, and the main flows (click, Ctrl+3, level change with the picker open, starring) by an end-to-end test.

## Assumptions

- "Recently used" is not used for the order: the code keeps only one last-active model per device, not a list.
- The model list, its grouping into providers, the profile's exclusions and the effort data come from what the chat already
  provides; no new model data is introduced.
- Provider icons are a fixed mapping for the known vendors plus a letter fallback; custom provider icons are not part of
  this feature.
- The shortcuts are local to the open picker and bound to Ctrl on every platform (not Cmd); a system that reserves a chord
  is accepted (see Edge Cases).
- Existing preference storage with a vault scope is reused for favorites and is already synchronised (ADR 0001); no new
  table is expected. Planning confirms this before relying on it.
- Existing chat actions for model choice and reasoning choice, the existing fuzzy search, and the existing profile
  select behavior are reused unchanged.
- The visual look follows `DESIGN.md` and the shared components; the screenshot of T3 Code is a model for layout, not for
  colors or exact sizes.

## Not in scope

- Agent configuration in settings (profiles, rights, providers) and any other composer control. The approval control is
  the one exception: it moves into the picker (FR-028).
- "Standard / Fast" and "Cyber Access".
- Per-device favorites, recently used models, drag-to-reorder favorites, model descriptions or pricing in the rows.
- Changing how models are installed, loaded or listed.

## Notes for planning

- The layout shape the operator proposed: one dialog component and one drawer component sharing the picker logic, a pure
  ordering function (favorites, top five, provider filter) with its own check script like
  `scripts/check-chat-model-search.ts`, a provider-icon mapping, and a favorites composable over the existing vault
  preferences. The old effort select is removed once the panel covers its states.
- The reasoning level is remembered per model in a vault preference and the chat's effort state covers the displayed
  model. Since the panel only ever shows the chosen model, that existing state serves it unchanged (planning, research
  R6); no per-model read for other models is needed.
- The plan MUST read `DESIGN.md` first (constitution: ui-design) and the existing popover and drawer for the search-focus
  and outside-click handling they carry for the model select.
