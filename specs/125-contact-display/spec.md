# Feature Specification: Readable Contact Names

**Feature Branch**: `feat/contact-display`

**Created**: 2026-12-21

**Status**: Draft

**Input**: User description: Improve how contacts are displayed: hide cryptic npub addresses, use a stable human-readable name derived from an npub when no saved name exists, show saved names in the file browser and sharing UI, and seed readable name fields when a new vault identity or an unnamed contact is created.

## User Scenarios & Testing

### User Story 1 - Recognize contacts without a saved name (Priority: P1)

When a contact has a vault address but no user-provided name, its given and family name fields are filled with a readable name generated from that address. The same address always produces the same generated name, including in another view or after reopening the app.

**Why this priority**: Raw public keys are difficult to recognize and make contact lists and sharing controls hard to scan.

**Independent Test**: Inspect a contact with a vault address and no user-provided name and verify its given and family name fields contain a readable generated name; inspect it in multiple contact-related views and verify the same name is shown each time.

**Acceptance Scenarios**:

1. **Given** a contact with a vault address and no user-provided name, **When** its name is initialized, **Then** its given and family name fields are filled with the readable generated name and contact-facing views show that name instead of the npub.
2. **Given** the same vault address is shown in separate views or app sessions, **When** its fallback label is resolved, **Then** the label is identical.
3. **Given** two contacts have different vault addresses, **When** their names are generated, **Then** each name is determined by its own address and remains stable.
4. **Given** an existing contact has a vault address and no user-provided name, **When** its contact data is loaded, **Then** its given and family name fields are filled with its generated name.

### User Story 2 - See saved contact names in file sharing (Priority: P1)

When a user has assigned a name to a contact, the file browser and file-sharing controls use that name wherever they identify the contact. If no user-provided name exists, they use the readable generated name stored in the contact's given and family name fields.

**Why this priority**: A name already maintained by the user should be the primary label for selecting, reviewing, and finding a file-share recipient.

**Independent Test**: Add a saved name to a contact with a vault address and inspect the file-browser contact list, share recipient picker, and existing share rows; repeat without a saved name.

**Acceptance Scenarios**:

1. **Given** a contact has a saved display name, **When** it appears in the file browser or a file-sharing view, **Then** the saved name is displayed.
2. **Given** a contact has no saved display name, **When** it appears in the file browser or a file-sharing view, **Then** its generated name is displayed.
3. **Given** a contact's saved display name changes, **When** the file-browser or sharing view refreshes, **Then** the new saved name replaces the prior label.

### User Story 3 - Start with a readable name for a new vault (Priority: P1)

When a user creates a vault, its own contact keeps the fixed label “Ich”. Its given and family name fields are initialized from a readable name derived from the new vault address. The user can replace those defaults with their real name during onboarding or later in the contacts area.

**Why this priority**: A vault address should be recognizable from its first use and should not require the user to discover and fix an empty or cryptic name later.

**Independent Test**: Create a fresh vault and verify that “Ich” remains the own-contact label, its given and family name fields contain a readable generated name, and the user can replace them during onboarding or later in the contact editor.

**Acceptance Scenarios**:

1. **Given** a new vault is created and receives its vault address, **When** its own contact is initialized, **Then** “Ich” remains its label and the deterministic readable name is saved in its given and family name fields.
2. **Given** the generated name fields are shown during onboarding, **When** the user enters their real name, **Then** the real name is saved in those fields while the own-contact label remains “Ich”.
3. **Given** the vault has already been created, **When** the user edits the own contact later, **Then** the user can replace the generated name fields with their real name while the own-contact label remains “Ich”.

### User Story 4 - Give imported unnamed contacts a readable name (Priority: P1)

When a user imports a contact with a vault address but no usable name, the contact is created with the readable name derived from that address in its name fields. The name is visible in the contact overview and can be changed later.

**Why this priority**: Imported contacts should be recognizable as soon as they appear, without showing an npub or requiring an extra naming step.

**Independent Test**: Import a contact with a vault address and no name, then verify its saved and visible name is stable and editable; import a contact with a name and verify the imported name is preserved.

**Acceptance Scenarios**:

1. **Given** an imported contact has a vault address and no usable name, **When** the import is accepted, **Then** the generated readable name is saved in its name fields and shown in the contact overview.
2. **Given** an imported contact has a usable name, **When** the import is accepted, **Then** that name is preserved.
3. **Given** an imported unnamed contact has been created, **When** the user edits it, **Then** the user can replace its generated display name.

### User Story 5 - Select and filter file shares by contact (Priority: P1)

When a user shares a file or folder, they can select multiple contacts in one selector and set each contact's access level. In the file-share overview, they can filter shares by one or more contacts. No separate per-contact share view is required.

**Why this priority**: A user can grant one item to several people at once and can find all items shared with a particular person from the existing overview.

**Independent Test**: Share a file or folder with multiple contacts from one selection, remove a contact from the selection, and filter the overview by one or more selected contacts.

**Acceptance Scenarios**:

1. **Given** contacts with confirmed vault addresses are available, **When** the user selects several contacts in the share dialog, **Then** each selected contact appears as a recipient with the default access level and can be changed individually.
2. **Given** a file or folder has recipients selected, **When** the user removes a contact from the selection and saves, **Then** that contact no longer has access.
3. **Given** no contacts are selected, **When** the user saves the share, **Then** no contact has access to it.
4. **Given** the file-share overview contains shares for different contacts, **When** the user filters by one or more contacts, **Then** only shares granted to at least one selected contact are shown.
5. **Given** no contact filter is selected, **When** the file-share overview is shown, **Then** it shows all shares.

## Edge Cases

- A user-provided name that is empty or contains only whitespace is treated as absent.
- The generated label remains stable for valid vault addresses and does not expose the address as its visible fallback.
- A generated label can collide with another contact's label; the UI still retains the correct underlying contact identity when the user selects or manages it.
- Existing shares may contain an older stored contact label; the current saved contact name takes precedence, with the generated label used if no saved name is available.
- Importing an unnamed contact with no vault address is outside the generated-name behavior; no address-derived name can be created for it.

## Requirements

### Functional Requirements

- **FR-001**: The system MUST fill the given and family name fields of a contact with a vault address and no user-provided name with a readable, human-friendly generated name.
- **FR-002**: The system MUST derive a readable given-name and family-name pair deterministically from the vault address so the same address always yields the same pair across views and app sessions.
- **FR-003**: The system MUST preserve and prefer a contact's user-provided name over its generated name.
- **FR-004**: The file browser and file-sharing recipient and share views MUST show the saved display name or generated fallback label instead of an npub address.
- **FR-005**: The system MUST preserve the vault address as the contact's identity for selection and share operations regardless of the visible label.
- **FR-006**: The system MUST refresh displayed labels when the saved contact name changes.
- **FR-007**: When a new vault identity is created, the system MUST save its deterministic readable name in the own contact's given and family name fields while keeping the own-contact label “Ich”.
- **FR-008**: The user MUST be able to replace the own contact's generated given and family name during onboarding and edit them later; the own-contact label MUST remain “Ich”.
- **FR-009**: When a contact with a vault address is imported without a usable name, the system MUST save its deterministic readable name in the contact's name fields.
- **FR-010**: When an imported contact already has a usable name, the system MUST preserve that name instead of replacing it with a generated name.
- **FR-011**: The user MUST be able to edit the generated given and family names after a contact has been imported.
- **FR-012**: The system MUST initialize the given and family name fields with the deterministic generated name for every existing contact with a vault address and no user-provided name, without replacing a user-provided name.
- **FR-013**: The file-share dialog MUST let the user select multiple confirmed contacts in one selector, keep each recipient's access level editable, and treat an empty selection as no recipients.
- **FR-014**: The file-share overview MUST let the user filter shares by one or more contacts; a share matches when it grants access to at least one selected contact. An empty filter MUST show all shares.

### Key Entities

- **Contact**: A person or vault known to the user, with an optional saved display name and a vault address used as identity.
- **Generated contact label**: A readable, stable fallback label associated with a vault address when the contact has no usable saved display name.
- **File share grant**: A permission connecting a contact identity to a shared file or folder; its visible label follows the current contact name resolution.

## Success Criteria

### Measurable Outcomes

- **SC-001**: In the file browser's contact list and file-sharing views, no contact's npub is used as the normal visible fallback label.
- **SC-002**: Repeatedly resolving one vault address produces the same readable first and family name in every contact-facing view and across app sessions.
- **SC-003**: For a contact with a saved name, all inspected file-browser and sharing views show that saved name after the contact data refreshes.
- **SC-004**: Users can still select and manage the correct contact when two contacts happen to have identical generated labels.
- **SC-005**: Every newly created vault keeps the own-contact label “Ich” and has a readable generated name in its given and family name fields, which the user can replace during onboarding or later.
- **SC-006**: Every contact with a vault address and no user-provided name, including imported and existing contacts, has readable generated given and family names when it appears in the contact overview.
- **SC-007**: A user can select multiple recipients in one share dialog and filter the file-share overview by contact without opening a separate per-contact view.

## Assumptions

- A usable user-provided name is a non-empty name after trimming surrounding whitespace.
- Generated names are stable across app sessions and independent of mutable contact data. When used to initialize a contact, they are saved in the given and family name fields; a user-provided name takes precedence.
- If a contact already has a user-provided name, the system preserves it and does not replace it with a generated name.
- The address remains available to the application for identity and share operations, even when it is not shown as the normal label.
- This change covers contact-facing file-browser and file-sharing surfaces; explicit identity and diagnostic screens may continue to present vault addresses when needed to distinguish or verify an identity.
- The own contact keeps its established special presentation as “Ich” in the local address book. Its generated given and family name are editable defaults, not a change to that label.
- Contact filtering is part of the existing “Meine Dateifreigaben” overview; the file browser does not add a separate outgoing-share view for each contact.
