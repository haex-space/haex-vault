# Feature Specification: First-open questions (device name, vault address)

**Feature Branch**: `feat/104-first-open-onboarding`

**Created**: 2026-11-29

**Status**: Implemented

**Input**: User description (operator, 2026-11-29): "ich brauche noch einen onboarding prozess für nutzer. 1. wenn die
vault das erste mal auf einem neuen gerät geöffnet wurde, soll ein dialog/drawer hochkommen, der den nutzer nach einem
namen für dieses gerät fragt. das soll IMMER passieren, sobald wir auf einem neuen gerät sind. 2. wenn die vault das
aller erste mal überhaupt geöffnet wird, sollte außerdem die Kontakt Karte für den Nutzer abgefragt werden, damit
beim teilen des Kontaktes die anderen nutzer wissen, wie er heißt." and "bitte baue den kaputten wizard aus".

## Clarifications

### Session 2026-11-29 (operator)

- Q: Why is the wizard of spec 002 removed? → A: It never ran. It started only while `known_devices.alias` was
  empty, but the bootstrap wrote the placeholder "HaexVault" into it on the first open, so the route guard never
  saw an empty alias. The operator said to remove it ("ausbauen"), not to repair it.
- Q: Form? → A: A drawer over the workspace (the form of the create and link sheets), not a page of its own.
- Q: May the vault address name be skipped? → A: Yes, with "Später"; it is asked once per vault, never again after an
  answer or a skip. The device name cannot be skipped.
- Q: What about the model, speech-recognition and voice steps of the removed wizard? → A: They go with it. The
  settings offer the same choices (models, speech recognition, voice). This amends spec 002 US1 (model choice in
  the wizard) and spec 081 FR-012a / US5 (voice step in the onboarding).

### Session 2026-12-25 (operator)

- Q: Do the questions stay in a drawer? → A: No. Spec 127 moves them onto pages of the first-start onboarding (its
  FR-006). When they are asked, and that only the own name can be skipped, stays as written here.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A new device is named (Priority: P1)

Whenever a vault is opened on a device that has no name yet, a drawer asks for one before anything else can be
used. The field starts with the host name of the device.

**Independent Test**: create a vault on a fresh installation, or open a copy of a vault there; the drawer comes up
and does not close until a name is saved.

**Acceptance Scenarios**:

1. **Given** a vault is opened on a device that has no name, **When** the workspace shows, **Then** a drawer asks
   "Wie heißt dieses Gerät?", prefilled with the host name (or "Neues Gerät" when there is none), and it cannot be
   dismissed without a name.
2. **Given** the name is saved, **When** the vault is opened on this device again, **Then** nothing is asked.
3. **Given** a device is linked to a vault (the link form asks for the device name), **When** the vault opens,
   **Then** the drawer does not come up: the device was named.
4. **Given** the drawer is left without saving (the app is closed), **When** the vault is opened again, **Then** it
   comes up again.

### User Story 2 - The own vault address gets a name on the very first open (Priority: P2)

On the very first open of a vault, before the device name, the drawer asks who the person is. The name goes on the
own contact "Ich", so that others see it when the vault address is shared.

**Acceptance Scenarios**:

1. **Given** a vault is new and has one device, **When** its workspace shows for the first time, **Then** the
   drawer first asks "Wer bist du?", then the device name.
2. **Given** the generated given and family names are prefilled (or the user has entered their own name),
   **When** the user continues, **Then** the current values become the name parts of the own contact and are
   asked nowhere else. The display name of "Ich" stays unset (spec 060 FR-003), so the form writes name parts only.
3. **Given** the user chooses "Später", **When** the vault is opened again or on another device, **Then** the
   the question is not asked again; the name stays editable in the address book.
4. **Given** a device joins a vault that has other devices, or the contact-name question was answered or skipped
   already, **When** it opens the vault, **Then** only the device name is asked.

## Requirements _(mandatory)_

- **FR-001**: A device without a name MUST be asked for one on every open of the workspace until it has one. A
  device named when it was linked MUST NOT be asked.
- **FR-002**: The own contact's name MUST be asked only on the very first open of a vault: the device has no name,
  it is the only device of the vault, and the question was not answered or skipped before. A generated name is
  only a default and MUST NOT suppress the question. The answer, or "Später", is stored as the vault-wide
  preference `onboarding.contact_card`, which syncs to every device.
- **FR-003**: The bootstrap MUST leave the alias of a new installation empty; only a link names it up front
  (`HaexBootstrap::with_alias`).
- **FR-004**: The drawer MUST NOT be dismissible; the device step has no skip, the contact step has "Später".
  Skipping the contact step MUST leave its generated given and family name defaults in place.
- **FR-005**: The wizard of spec 002 (route `/onboarding/[instance]`, the `onboarded` middleware and the alias,
  model, speech-recognition and voice steps) MUST be removed.
- **FR-006**: Errors MUST show as toasts, a missing device name directly under its field (constitution rule on UI
  feedback).

## Out of scope

- Devices named "HaexVault" by the old bootstrap keep that name; they are not asked again (they were not new).
- The backend commands behind the removed model steps (`catalog_recommend_tiers` and the speech-recognition
  counterpart) stay until a follow-up removes them.
