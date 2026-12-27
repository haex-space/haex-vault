# Feature Specification: First-start onboarding and permissions page

**Feature Branch**: `docs/127-first-start-onboarding`

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description (operator, 2026-12-25): "bei jedem ersten start kommt ein onboarding hoch, dass den nutzer
durch mehrere aufgeräumte und übersichtliche views führt, um alles einzurichten. das hätte ich auch gerne" and "die
berechtigungsabfrage kommt ebenfalls im onboarding. so eine view mit allen benötigten berechtigungen hätte ich auch
gerne", with the Android app Gadgetbridge as the model.

## Clarifications

### Session 2026-12-25 (operator)

- Q: Where do the own name and the device name come? → A: In any case before linking with further devices.
- Q: Is linking a further device a step of the onboarding? → A: No.
- Q: Pages or the drawer of spec 104? → A: Pages of their own. This amends spec 104 (the form of its questions, not
  its rules on when they are asked).
- Q: What else is taken from Gadgetbridge? → A: The permissions page in the settings, the hint at a setting whose
  permission is missing, the way out after a refusal for good, and hints that do not come back once dismissed. Device
  cards and an overview page with tiles are separate, later specs.

### Session 2026-12-26 (operator)

- Q: What does a person see first when they link this device? → A: Only the button to scan the QR code, and below it a small
  link to enter the data by hand.
- Q: What follows the scan? → A: A new drawer in which everything is filled in and only the passphrase is left to enter.
- Q: What follows the link? → A: As soon as the sync is finished the person is inside the vault, without entering the
  passphrase again. This amends spec 024 and spec 085, where the new vault was opened from the list.

### Planning 2026-12-25

- FR-012: "not asked again" holds for questions HaexVault raises by itself. Scanning, recording and the contacts sync cannot
  work without their permission, so a tap there may ask again after a first refusal (research R3).
- SC-002: the agreed pages take 5 taps on a desktop and 7 on Android, not 6 (research R9).

## Open questions

- **Scope of a dismissed hint** (operator): this spec says "on this device" (Key Entities), but the plan stores it as a
  device-scoped preference, which lives inside one vault. A hint dismissed in one vault shows again in another vault on
  the same device. Should a dismissal hold per vault and device (as planned; then this spec's wording changes) or for
  the whole device (then it needs storage outside the vaults)? To be answered before the hints are built (PR E).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A new user is led from the first start into their vault (Priority: P1)

A person starts HaexVault for the first time. Instead of a start page with three buttons they get one page after the
other, each with one topic, a short text and one main button; a progress indicator shows how many pages there are.
Welcome (with language and color scheme), the vault, their name, the name of this device, and a last page that opens
the vault.

**Why this priority**: it is the request itself, and it is useful without any of the other stories.

**Independent Test**: on a fresh installation, go through all pages with "Next"; the vault opens, its language, color
scheme, own name and device name are the ones chosen, and nothing is asked again at the next start.

**Acceptance Scenarios**:

1. **Given** a fresh installation without a vault, **When** HaexVault starts, **Then** the welcome page shows, with a
   choice of language and color scheme that takes effect at once.
2. **Given** the page about the vault, **When** the person creates a vault, **Then** it stores the chosen language and
   color scheme, and the pages for the own name and then the device name follow.
3. **Given** the page about the vault, **When** the person opens an existing vault file instead, **Then** the vault's
   own language and color scheme win, and only what spec 104 still has to ask is asked.
4. **Given** the page about the vault, **When** the person already has a vault on another device, **Then** one plainly
   worded choice ends the onboarding and leads to the start page, where linking is offered as today.
5. **Given** the page for the own name, **When** the person chooses "Later", **Then** the device name follows and the
   own name is not asked again (spec 104).
6. **Given** the last page, **When** the person chooses the main button, **Then** the vault opens; setting up the AI is
   offered there as a second, optional way and leads to its settings.
7. **Given** the onboarding was completed or left for the start page, **When** HaexVault starts again, **Then** the
   start page shows, not the onboarding.

---

### User Story 2 - All permissions on one page, with their reasons (Priority: P1)

On Android the second page lists every permission HaexVault can use, each with one sentence on what it is for. The
person allows them one by one, allows all recommended ones with one button, or goes on without any.

**Why this priority**: it is the second half of the request. Today each question appears unannounced in the middle of
another task, and the one for the local network decides whether devices sync directly.

**Independent Test**: on a fresh Android installation, choose "Allow recommended"; the system asks for each recommended
permission in turn, and the page shows which ones were allowed.

**Acceptance Scenarios**:

1. **Given** the permissions page on Android, **When** it shows, **Then** it has the groups "Recommended", "Optional"
   and "Allowed", and each permission is in the group of the table below, or in "Allowed" once it is granted.
2. **Given** a permission that is not allowed, **When** the person chooses its button, **Then** the system asks, or its
   settings page opens where the system has no question; back in HaexVault the row shows the new state by itself.
3. **Given** several recommended permissions are missing, **When** the person chooses "Allow recommended", **Then** the
   system asks for one after the other, and refusing one does not stop the rest.
4. **Given** no permission was allowed, **When** the person chooses "Next", **Then** the onboarding goes on without a
   warning, and a feature asks when it is first used, as today.
5. **Given** a permission this version of the system does not have, **When** the page shows, **Then** it is not listed.
6. **Given** a desktop, **When** the onboarding runs, **Then** there is no permissions page and the progress indicator
   does not count one.

| Permission    | What it is for                                   | Group       |
| ------------- | ------------------------------------------------ | ----------- |
| Local network | Link and sync directly with devices on the Wi-Fi | Recommended |
| Notifications | New messages                                     | Recommended |
| Camera        | Scan QR codes and passes                         | Recommended |
| All files     | Show and sync the files of this device           | Optional    |
| Microphone    | Voice input and the voice assistant              | Optional    |
| Contacts      | Keep the address book and the phone's in step    | Optional    |

---

### User Story 3 - Permissions can be looked up and changed later (Priority: P2)

The same list is a page of the settings on Android. A permission the system no longer asks for leads to HaexVault's page
in the system settings.

**Why this priority**: people skip permissions at first and existing users never see the onboarding.

**Independent Test**: refuse a permission until the system stops asking, open the page in the settings, choose the
button; the system settings open, and after allowing it there the row shows "Allowed".

**Acceptance Scenarios**:

1. **Given** Android, **When** the person opens the settings, **Then** the permissions page is there, and the search of
   the settings finds it.
2. **Given** a permission refused for good, **When** the person chooses its button, **Then** HaexVault's page in the
   system settings opens instead of nothing happening.
3. **Given** a permission is changed in the system settings, **When** the person returns, **Then** the page shows it.

---

### User Story 4 - A setting says when its permission is missing (Priority: P3)

Where a setting or feature is switched on but cannot work because its permission is missing, a hint directly above it
names the permission and leads to it on the permissions page.

**Why this priority**: it explains why something does not work; the feature itself is not blocked without it.

**Independent Test**: switch on the sync with the phone's contacts, take the permission away in the system settings and
open the setting: the hint shows, and choosing it leads to the row "Contacts".

**Acceptance Scenarios**:

1. **Given** a feature is on and its permission is missing, **When** its setting shows, **Then** a hint above it names
   the permission; it is gone once the permission is allowed or the feature is off.
2. **Given** the person chooses the hint, **When** the permissions page opens, **Then** that permission is at the top,
   under "Needed for <setting>".
3. **Given** the person dismissed the hint, **When** the setting shows again, **Then** the hint stays away until a
   permission is missing that was not missing at the time.

---

### User Story 5 - Linking this device takes a scan and a passphrase (Priority: P1)

On the start page a person chooses to link this device with a vault. They see one button, scan the code of their other
device, enter a passphrase and are inside their vault when the transfer is finished.

**Why this priority**: it is the way in for everyone who already uses HaexVault, and today it shows all fields before the scan
and asks for the passphrase a second time after it. It is useful without any of the other stories.

**Independent Test**: show a code on a main device, scan it on a new installation, enter the passphrase, confirm on the main
device; the workspace of the vault opens by itself with the data of the main device.

**Acceptance Scenarios**:

1. **Given** the start page, **When** the person chooses to link, **Then** the drawer shows the button to scan the QR code and
   below it a small link to enter the data by hand, and no field.
2. **Given** that drawer, **When** a valid code is scanned, **Then** the camera closes and a drawer for the new vault shows, with
   the name of the vault and the name of this device filled in and the focus on the passphrase.
3. **Given** that drawer, **When** the person has no camera or does not want to use it, **Then** the small link leads to the same
   fields with the one for the code on top; a pasted link text fills them as a scan does.
4. **Given** the link was started and confirmed on the main device, **When** the transfer is finished, **Then** the vault opens
   by itself, without a button and without asking for the passphrase.
5. **Given** a link that was paused and went on, also after a restart of the app, **When** it is finished, **Then** the vault
   opens by itself too; after a restart the passphrase is asked once, to go on with the link.
6. **Given** the vault cannot be opened after the link, **When** that happens, **Then** a toast says why, and the vault is on the
   start page with its passphrase asked as for any other.

### Edge Cases

- The camera is refused, busy or missing: a toast says so, and the drawer with the button and the small link stays.
- The code is one without a vault name (an older or typed code): the field for the name is empty and has the focus.
- The name of the vault is already taken on this device: the error stands under its field, and nothing else is lost.
- The code came with servers that could not all be taken over: the drawer opens with the servers visible, as in spec 085.
- The link fails or is refused: the way back leads to the button to scan, because a code can be used once only.

- The app is closed in the middle: before a vault exists, the onboarding starts again at the welcome page; afterwards
  the vault is on the start page, and opening it asks the remaining names.
- An existing installation is updated: a device that has a vault does not get the onboarding.
- All vaults of a device are deleted later: the start page shows, not the onboarding.
- A second vault is created from the start page: only the pages for the names show, by the rules of spec 104, without
  welcome and permissions.
- Creating the vault or opening the file fails: the error is a toast, the page and what was entered stay.
- Going back: every page before the vault was created can be reached again; a created vault is not undone.
- A narrow phone with the keyboard open and a large font: the main button of each page stays reachable.
- A link, a pass or a file is opened with HaexVault before the onboarding is done: it waits until a vault is open, as
  today.
- Android's back gesture goes one page back, and on the first page leaves the app.

## Requirements _(mandatory)_

### Functional Requirements

#### Onboarding

- **FR-001**: On a device where HaexVault has no vault and the onboarding was neither completed nor left, the start MUST
  show the onboarding instead of the start page. This state belongs to the device and MUST NOT sync.
- **FR-002**: The pages MUST come in this order: welcome, permissions (only where the system has any to grant), vault, own
  name, device name, finish. Each page has one topic and one main button, and a progress indicator counts only the
  pages this person gets. Once a vault is open, that number MUST NOT change.
- **FR-003**: The welcome page MUST offer language and color scheme, effective at once. A vault created in the onboarding
  MUST store both; an opened vault that has its own keeps them.
- **FR-004**: The vault page MUST offer creating a vault and opening a vault file, by the same rules as the start page.
- **FR-005**: Linking MUST NOT be a page or an action of the onboarding. The vault page MUST offer a way to the start page
  for a person who has a vault on another device, worded so that they recognize themselves.
- **FR-006**: The own name and the device name MUST be asked on pages of their own, which replace the drawer of spec 104.
  When they are asked, and that only the own name can be skipped, stays as spec 104 says (its FR-001 and FR-002).
- **FR-007**: No device MUST be linked before its name is known: on the device that shows the code the names come first,
  and on the new device the link form MUST show the field for the device name openly, filled in, and require it.
- **FR-008**: The finish page MUST open the vault with its main button and offer the setup of the AI as an option. Nothing
  is downloaded or signed in to without that choice.

#### Permissions

- **FR-009**: HaexVault MUST have one list of its permissions, with name, reason and group, which the onboarding, the
  settings and the hints share.
- **FR-010**: The state of a permission MUST come from the system each time a page shows and when the person returns to the
  app; HaexVault MUST NOT remember an answer in its place.
- **FR-011**: "Allow recommended" MUST ask only for the missing permissions of the group "Recommended", one after the other.
- **FR-012**: No page MUST require a permission. Without the answer in the onboarding, features MUST ask when first
  used, as before (spec 106 FR-021 for the local network, which this requirement amends: not again after a first
  refusal). HaexVault MUST NOT raise a question by itself for a permission that was answered; only a tap on something
  that cannot work without the permission, such as scanning or recording, may ask again after a first refusal.
- **FR-013**: Where the system no longer asks, the button MUST open HaexVault's page of the system settings.
- **FR-014**: The settings MUST have the permissions page on Android, and not where the system has no such permissions.
- **FR-015**: A setting or feature that is on and lacks its permission MUST show a hint directly above it that leads to the
  permission. A dismissed hint MUST stay away until another permission is missing.

#### Linking this device

- **FR-017**: Linking from the start page MUST begin with the button to scan the QR code and, below it, a visibly quieter link
  to enter the data by hand. No field shows before one of the two was chosen, on every platform.
- **FR-018**: After a scan the person MUST have only the passphrase left to enter: the names of the vault and of this device are
  filled in and can be changed, and the code and the servers stay out of the way. A scan alone MUST NOT start the link.
- **FR-019**: When a link is finished, HaexVault MUST open the vault by itself, without asking for the passphrase again and
  without a further tap. This holds for a link that was paused, too.
- **FR-020**: The passphrase MUST NOT leave the device. HaexVault MUST keep it in memory only from the start of the link until
  the vault is open, MUST NOT write it anywhere, and MUST erase it when the link fails, is cancelled or was opened.

#### Feedback

- **FR-016**: Failures MUST be toasts and wrong input MUST be shown under its field; an allowed permission is shown by its
  row, not by a message.

### Key Entities

- **Onboarding state**: whether this device has completed or left the onboarding; device-local.
- **Permission**: name, reason, group (recommended or optional), the features that need it, and its current state from the
  system (allowed, not decided, refused once, refused for good, not present).
- **Dismissed hint**: which missing permissions the person has seen and dismissed on this device.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A person who has never seen HaexVault is in their own vault within 2 minutes of the first start.
- **SC-002**: The pages need at most one decision each, and with the suggested values at most 5 taps on a desktop and 7 on
  Android, "Allow recommended" included, lead from the first page to the open vault, apart from typing the vault's name and
  passphrase and answering the system's questions.
- **SC-003**: After "Allow recommended" and agreeing to every question, linking, a chat message and scanning a code bring
  up no further system question.
- **SC-004**: From a refused permission to the place that allows it takes at most 2 taps on the permissions page.
- **SC-005**: On a device with an existing vault, an update shows no onboarding page.
- **SC-006**: From the start page to the open vault, linking takes at most 3 taps on the new device (link, scan, start), apart
  from entering the passphrase and answering the system's questions, and the passphrase is asked for in one place only.

## Assumptions

- The passphrase of the linked vault is chosen anew on this device and may differ from the one on the other device, as spec 024
  says. It is entered twice in the same drawer, as when a vault is created: a typing error would otherwise show only at the
  next start, when the vault no longer opens.
- The main device still confirms the new device, as spec 024 says; nothing changes there.
- "Every first start" means once per device, not once per vault.
- Passwords, the AI and storage are set up in their own places; the onboarding only points to the AI.
- iOS is deferred until an Apple licence exists; the list of permissions leaves room for it.
- The check and the request of the local network permission come from spec 106, stage C2.
- Spec 106 (research R13) decided against asking at the first start, because the person has no reason yet. The page with
  reasons answers that; the question before the first link stays for everyone who skipped it.
