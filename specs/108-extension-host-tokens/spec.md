# Feature Specification: The host tells extensions the colours (design system, step 2)

**Feature Branch**: `docs/108-host-tokens`

**Created**: 2026-12-03

**Status**: Implemented

**Input**: User description (operator, 2026-12-03): design system step 2, host and SDK. The host sends the colour
tokens to extensions in the context, next to theme and locale. haex-vault derives the finished token map for the colour
scheme currently shown (contrast and tints stay in the appearance code, once) and sends it as a flat map in the
extension context, field `tokens`; it is re-sent on every appearance or scheme change, so the SDK fires
`haextension:context:changed`. The SDK gets `tokens` in `ApplicationContext` as pure data and applies nothing. The
layer's plugin (haextension#196) and its token lists are step 1 and are the interface. Out of scope: the appearance
controls (seven instead of five), the rename in haex-vault, haex-vault's pin, the migration of the extensions (steps 3 and 4).
Third-party extensions only receive the data and may ignore it. No backward compatibility. The design is
[`docs/plans/2026-12-03-design-system-design.md`](../../docs/plans/2026-12-03-design-system-design.md), section
"Delivery to the extensions"; step 1 is [spec 107](../107-design-system-tokens/spec.md).

## Background

An extension is a sandboxed frame with its own document, so the colours haex-vault sets on its own page do not reach
it. Today the host tells a frame two things: the colour scheme (`light`, `dark` or `system`) and the language, in the
extension's context, once when the frame asks and again when either changes. The colours the person chose in the
appearance settings (spec 035) never arrive, so every extension hard-codes colours of its own and looks like another
product.

Step 1 (spec 107) gave the shared UI layer the means to use them: a fixed list of 27 colour token names a host may
send, and a plugin that applies a map of names and values to the extension's own page. It idles today because no
host sends anything. This spec is the sending side: what the host puts into the context, when, and how the SDK
carries it.

Three findings from reading the code shape the scope:

- **The map is the colours as haex-vault shows them now.** The appearance code derives the final values (it lifts a
  colour until its text reads, tints the surfaces) for the scheme in use. Doing that again in the extension would
  give a second, different result, so the host derives once and sends finished values.
- **The SDK is its own repository** (`haex-space/vault-sdk`, currently 6.1.0), not a package of the haextension
  repository. The apps of the haextension repository pin an older release of it by an override.
- **haex-vault opens an extension only as a tab** (an `iframe`); the manifest's `displayMode` is accepted and ignored
  (spec 017 FR-014). The SDK's second mode, a native window, is not something haex-vault produces, so there is
  one delivery path to build and test here.

## Clarifications

### Session 2026-12-03 (operator, design session; the code findings above are mine)

- Q: What does an extension receive? → A: The token names and their current values, next to `theme` and `locale`,
  in the field `tokens` of the context. Whether it uses them is its own business; the SDK applies nothing.
- Q: Who derives the values? → A: The host, once, in the appearance code. The extension receives finished values.
- Q: Third-party extensions? → A: They receive the same data and may ignore it; only extensions of ours are checked
  (spec 107).
- Q: Backward compatibility? → A: None. haex-vault has no users yet; a field is added, nothing is aliased.
- Q: One map per scheme or only the scheme shown? → A: Only the scheme shown; the `theme` field stays separate and
  `system` is resolved by the host.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A colour the person changes arrives in the open extension (Priority: P1)

A person has a tool extension open in a tab and changes a colour in the appearance settings (the accent, say). The
extension, which extends the shared UI layer, takes the new colour at once: buttons, focus rings and links change
without reloading the tab and without the extension doing anything of its own.

**Why this priority**: This is the point of the whole design system. Without it the extensions can look like
haex-vault only in the defaults, and the user's choice stops at the edge of every tab.

**Independent Test**: With an extension that extends the layer open in a tab, change the accent colour in the
appearance settings: the extension's primary colour changes within a second. Switch the colour scheme: it follows.

**Acceptance Scenarios**:

1. **Given** an extension open in a tab and the default appearance, **When** the person picks another accent colour,
   **Then** the extension's main-action colour is the new one within a second, with no reload.
2. **Given** the same tab, **When** the person switches between the light and the dark scheme, **Then** the extension
   shows the surfaces and text of that scheme, with the person's accent in it.
3. **Given** the scheme is `system` and the operating system changes between light and dark, **When** haex-vault
   follows it, **Then** the extension follows in the same moment.
4. **Given** the person resets the appearance to the defaults, **When** the reset applies, **Then** the extension
   returns to the defaults too, and no value of the earlier choice stays behind.

---

### User Story 2 - An extension that starts later gets the last context and catches pending colours (Priority: P1)

A person opens an extension (or reloads its tab) after they have changed colours. When no update is pending, the
extension shows those colours from its first context. If it opens during the throttle window, it gets the last
committed context first and then the latest coalesced context event.

**Why this priority**: Equal in weight to story 1: most extension starts happen after the person set their colours.
If an update is pending, the latest coalesced context must follow promptly so stale colours do not remain visible.

**Independent Test**: Change the accent, wait for the throttle window to settle, then open an extension: its first
context already carries the colours. Also open a frame during a burst and confirm the latest coalesced context event
replaces the last committed map.

**Acceptance Scenarios**:

1. **Given** a changed appearance with no pending throttled update, **When** an extension frame asks for its context,
   **Then** the answer carries the current colours next to the scheme and the language. During a pending update it may
   receive the last committed map first, followed by the latest coalesced context-change event.
2. **Given** a frame that is already open, **When** the colours change, **Then** it hears the change as an event
   with the whole new context.
3. **Given** the vault is locked or none is open, **When** the appearance changes, **Then** nothing is sent to a frame
   (there is none), and the next frame that opens still gets the current colours.

---

### User Story 3 - The extension shows the same colours as haex-vault (Priority: P1)

A person compares a button in haex-vault with a button in an extension. The colours are the same, including in the
cases where the appearance code adjusts a colour so its text stays readable.

**Why this priority**: "One product" is the goal; a second derivation in the extension would differ exactly in the
corner cases (a very light accent, a custom colour) where it matters.

**Independent Test**: For a set of appearances (the defaults, each preset, a very light and a very dark custom
accent, in both schemes), the values sent equal the values haex-vault applies to its own page for the tokens both
have.

**Acceptance Scenarios**:

1. **Given** any appearance and scheme, **When** the host builds the map, **Then** each value equals the one the host
   applies to its own page for the same token (the contrast adjustments included).
2. **Given** a custom accent that is too light for white text, **When** it is sent, **Then** the extension receives
   the adjusted accent and the matching text colour, as haex-vault shows them, and never the raw choice.
3. **Given** two derivations of the same appearance, **When** the code is changed, **Then** there is still only one
   (a test fails if the map is built by a second path).

---

### User Story 4 - The SDK carries the colours as data and applies nothing (Priority: P2)

An extension author reads the colours from the SDK's context like theme and locale and decides what to do. The SDK
neither paints nor requires anything: an extension that ignores the field works as before, and one on an older host
gets no field and no error.

**Why this priority**: Needed so that authors (ours and third parties) can use the data with types, but the delivery
itself already works through the host (stories 1 to 3) for an extension that reads the field without the type.

**Independent Test**: Type-check an extension that reads `context.tokens`; run the SDK's tests with a host that sends
the field, with one that does not, and with one that sends it empty.

**Acceptance Scenarios**:

1. **Given** the SDK, **When** an author reads the application context, **Then** `tokens` is a typed, optional flat
   map of names to colour values, next to `theme`, `locale`, `platform` and `deviceId`.
2. **Given** a host that sends no `tokens`, **When** the SDK delivers the context, **Then** the field is absent and
   nothing fails.
3. **Given** a context change that carries new tokens, **When** the SDK delivers it, **Then** the author's handler
   for the change hears it, as for a change of the scheme.
4. **Given** the SDK, **When** colours arrive, **Then** it writes nothing to the page, the storage or the network on
   their account.

---

### User Story 5 - A third-party extension is not affected (Priority: P3)

An extension from the marketplace that knows nothing of the colours keeps working exactly as before, and it learns
nothing it should not.

**Why this priority**: Guards against a regression in the part of the ecosystem we do not control.

**Independent Test**: Run an extension with an SDK from before this change against the new host: it works, and the
extra field is the only difference in its context.

**Acceptance Scenarios**:

1. **Given** an extension with an older SDK, **When** the host sends the larger context, **Then** it starts and runs
   as before.
2. **Given** any extension, **When** it reads the colours, **Then** it sees colour values only (no name of the
   person, no setting other than the colours as shown).

---

### Edge Cases

- The appearance changes many times in a second (a slider is dragged): the frames get the latest state promptly and
  are not flooded; the last state always arrives.
- The scheme is `system` and the system's scheme changes while no frame is open: the next frame gets the colours of
  the scheme then shown.
- A frame is opened while a token update is pending: its initial answer may contain the last committed map; the latest
  coalesced context-change event follows that answer and replaces it before the throttle interval elapses.
- The host's derivation has a value that is not a valid colour: it is never sent (the map holds only valid colours);
  the extension keeps the layer's default for that name.
- A token the host does not derive yet is left out; the extension keeps the layer's default for it. (Since spec 116
  the host derives all four brand tokens, `secondary` and `tertiary` with their foregrounds, so the map holds 27
  entries and nothing is left out for that reason.)
- Many extensions are open: each gets the event; the work of building the map is done once, not per frame.
- The vault is locked when the colours change: no frame, nothing to send; the colours are remembered for the next frame.
- An extension tries to send colours itself: it cannot; only the host's own window can set the context.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: The context an extension receives (on asking and in the change event) MUST carry a field `tokens`: a
  flat map from a colour token name to a CSS colour value, for the colour scheme currently shown.
- **FR-002**: The names in the map MUST be only names of the shared UI layer's host token list (spec 107, contract
  `theme.md`, 27 names), written as the layer expects them. A token the host does not derive is left out, never sent
  empty or with a placeholder.
- **FR-003**: The values MUST be the finished values haex-vault applies to its own page for the same token, derived
  once by the appearance code (contrast adjustments and tints included). No second derivation may exist.
- **FR-004**: When the colour scheme setting is `system`, the map MUST be the one of the scheme actually shown; the
  `theme` field keeps its three values as today.
- **FR-005**: Every value in the map MUST be a valid CSS colour of the kinds the layer's validator accepts; an invalid
  value MUST NOT be sent.
- **FR-006**: A change that changes the colours shown—an appearance control, reset, scheme change, or system-scheme
  change while the setting is `system`—MUST update the map. The resulting context MUST be sent to every open frame
  with the whole new context, subject to the burst coalescing in FR-009.
- **FR-007**: A frame that asks for its context MUST get the latest map already committed by the host. If a newer map
  is pending under FR-009, the answer may contain the prior map, but the latest coalesced context-change event MUST
  follow the initial response and replace it before the throttle interval elapses.
- **FR-008**: Colours the host learns while no frame is open (locked or no vault) MUST be kept and given to the next
  frame; no frame is addressed in that state.
- **FR-009**: Bursts of changes MUST be coalesced so that frames are not flooded; the last state MUST always be sent,
  and a coalesced change MUST NOT be lost.
- **FR-010**: The map MUST be built once per change, not once per frame.
- **FR-011**: Only haex-vault's own window may set the colours; an extension MUST have no way to set or alter the
  context of itself or another frame (as today for scheme and language).
- **FR-012**: The SDK (`haex-space/vault-sdk`) MUST declare `tokens` in `ApplicationContext` as an optional flat map of
  strings. The SDK MUST only carry it: it applies nothing to the page, the storage or the network, and a context
  without the field is valid.
- **FR-013**: A change of `tokens` alone MUST be delivered to the author's context-change handler like a change of
  scheme or language.
- **FR-014**: The host MUST add the field without removing or renaming one of the existing context fields; an
  extension built on an SDK from before the change MUST keep working.
- **FR-015**: There MUST be a test in haex-vault that pins the names the host may send to the contract's list, and a way
  to compare it with the layer's own list once haex-vault consumes the layer (step 3), so the two lists cannot drift.
- **FR-016**: While haex-vault's appearance code still uses the old neutral names, the host MUST translate `accent` to
  `hover` and `sidebar-accent` to `sidebar-hover`, including their `-foreground` tokens, at the one place the map is
  built. It MUST omit the neutral `secondary` and its foreground because `muted` already carries that value; it MUST
  NOT send either under `secondary` or duplicate it under `muted`. The translations are removed when step 3 renames
  the tokens in haex-vault. _Done in spec 115: the appearance code uses the layer's names and the map is a plain
  filter._
- **FR-017**: The map MUST contain colour values only. It MUST NOT carry any other setting, identity or content of
  the person.

### Key Entities

- **Token map**: the flat map of token name to colour value for the scheme shown; one per change, shared by all
  frames; a field of the context.
- **Extension context**: scheme (`theme`), language (`locale`), platform, device id and now the token map; what a
  frame gets when it asks and in every change event.
- **Host token list**: the 27 names the host may send (defined by the shared UI layer; the host's copy is tested
  against it).

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: After a change of an appearance control or of the scheme, an open extension shows the new colours
  within 1 second, with no reload, on desktop and on Android.
- **SC-002**: For every appearance of the test set (the defaults, each preset, a very light and a very dark custom
  accent; light and dark), 100 % of the values sent equal the values haex-vault applies to its own page for the same
  tokens.
- **SC-003**: An extension opened after a change never shows the default colours of the layer in its first paint
  (its first context carries the current colours).
- **SC-004**: Dragging an appearance control for 5 seconds delivers no more than 10 context changes per second to a
  frame, and the frame's final colours equal the final state.
- **SC-005**: An extension on an SDK from before this change starts and runs as before (no error, no behaviour
  change) against the new host.
- **SC-006**: The size added to a context stays below 4 KB, and with 20 open frames a change costs the host the same
  derivation work as with one.
- **SC-007**: No frame can set another frame's or its own colours (checked by the existing tests of the bridge's
  allowlist, extended with the new field).

## Assumptions

- Step 1 (haextension#194 to #197) is merged, so the layer's plugin and its token lists exist; this spec's host work
  can proceed before, but the end to end check (SC-001) needs it.
- The host keeps its appearance controls as they are (five, spec 035) in this step; so the tertiary colour and the
  brand secondary are not derived yet and are left out of the map (FR-002), the layer's defaults stay for them. Step 3
  adds the controls and then the names appear in the map without a change here.
- The SDK change is a pure addition (a new optional field), released as a minor version of `haex-space/vault-sdk`.
  An older SDK hands the host's object on as it is, so the field reaches an extension even before it updates the
  SDK; it only lacks the type. To verify in the plan.
- The haextension apps move to the new SDK release in step 4, not here (their override pins an older one).
- haex-vault produces only the tab (iframe) delivery; the SDK's native-window mode is untouched by this spec.
- The rate in SC-004 (10 per second) is a default chosen so a drag looks smooth and does not flood; the plan may
  change it with a measurement.
- No change to what an extension may do; permissions and the sandbox are untouched.
