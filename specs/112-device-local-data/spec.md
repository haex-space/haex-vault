# Feature Specification: Manage the data that stays on a device

**Feature Branch**: `docs/112-device-local-data`

**Created**: 2026-12-05

**Status**: Implemented (manual T047 open)

**Input**: User description (operator, 2026-12-05): HaexVault keeps data that never goes to other devices, in the vault file
(tables whose name ends in `_no_sync`) and in files next to the vault (logs, caches, downloaded models and similar). Today a
person cannot see what is there, how much space it takes, or delete it. The device-local data of the self-test (spec 111:
results, saved reports) and the debug logs (spec 098) are the first cases. Wanted: a way for a person to see the data that
stays on the device, by kind and size, and to delete what is safe to delete, in the whole app and not only for the
self-test. Not every such table may be cleared: device keys, the journals of migrations and the ratchet state of the chat
must stay, because deleting them breaks the app or the encryption; so each kind is classified as clearable or protected,
with a reason shown to the person, and a check fails when a new device-local table is added without a classification.
Deleting is permanent and removes the data from the vault file, not only hides it, after a confirmation that says what is
lost. The self-test results of spec 111 are the first clearable kind. Out of scope: data that syncs (it is part of the vault
and has its own rules), and the content of the vault itself.

## Clarifications

### Session 2026-12-05 (operator)

- Origin: while specifying the self-test (spec 111), the operator asked for a way to delete data from tables that do not
  sync, for the debug logs and for the whole app. It is its own feature because not every such table may be cleared.
- Each kind of device-local data is classified as clearable or protected, and the reason is shown to the person.
- A check fails when a new device-local table is added without a classification.
- Deleting is permanent and leaves nothing readable in the vault file.
- The page also lists the device-wide files that all vaults of the device share (downloaded models, caches), marked as
  shared, with a warning that deleting one affects the other vaults too.

### Session 2026-12-15 (operator)

- Q: Who decides whether the device-local data of an extension may be deleted, its author or the person? → A: Both. The
  author declares in the extension's signed manifest which of its device-local data is safe to delete; that part is
  deleted like any clearable kind. The person must still be able to delete all of an extension's device-local data if
  they want to, but only after a clear warning. This replaces research R6's "protected unless the manifest opts in".
- The core kinds that FR-002 protects (keys, journals, the chat's ratchet state and the others in data-model.md) stay
  protected; the decision is about the data of extensions.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - A person sees what stays on their device (Priority: P1)

A person opens a page of the settings that lists the data HaexVault keeps on this device only, grouped into kinds they
can understand (for example the diagnostic log, the results of the self-test, the progress of the sync, the downloaded
models, the thumbnails, the unsent chat messages, the keys of this device). Each kind shows how much space it takes, in
plain words what it is for, and whether the person may clear it or it is protected, with the reason.

**Why this priority**: People cannot decide what to delete, or trust that the app keeps nothing hidden, without seeing it.
It is useful on its own, before any deletion exists.

**Independent Test**: Open the page on a vault that has run for a while and check that every kind of device-local data is
listed with a size, a short description and a class, that the sizes add up to the total shown, and that a protected kind
shows its reason.

**Acceptance Scenarios**:

1. **Given** an unlocked vault, **When** the person opens the page, **Then** they see every kind of device-local data of
   this vault and device, each with its size, what it is for and whether it is clearable or protected.
2. **Given** a protected kind (device keys, journals of migrations, the ratchet state of the chat), **When** the person
   looks at it, **Then** the page says why it cannot be cleared and offers no way to clear it.
3. **Given** the diagnostic log and the self-test results, **When** the person opens the page, **Then** both are listed as
   kinds, the first one governed by spec 098 and the second by spec 111.
4. **Given** device-wide files that all vaults of this device share (downloaded models, caches), **When** the person opens
   the page, **Then** they are listed too, marked as shared by all vaults, with their size.
5. **Given** data changed since the page opened, **When** the person refreshes it, **Then** the sizes are current.

---

### User Story 2 - A person deletes a clearable kind (Priority: P1)

The person chooses a clearable kind and deletes it. The page tells them what will be lost or redone (for example "the
downloaded models are downloaded again when needed" or "messages not yet sent are lost") and asks for a confirmation. After
it, the data is gone from the device: it is no longer on the page, no longer in the vault file or the folder, and the space
it took is free. The app keeps working.

**Why this priority**: Deleting is the point of the feature, and the reason the operator asked for it: people must be able
to remove what stays on their device, the debug logs and test results first.

**Independent Test**: Delete the self-test results and check that the confirmation named the loss, that the kind is empty
afterwards, that the vault file no longer holds them (including unused pages of the file), and that the app and the other
kinds are unchanged.

**Acceptance Scenarios**:

1. **Given** a clearable kind with data, **When** the person deletes it, **Then** the page first says what will be lost or
   redone, and nothing is deleted until they confirm.
2. **Given** the person confirmed, **When** the deletion ends, **Then** the kind is empty, its space is free, and the page
   shows the new sizes.
3. **Given** a deleted kind, **When** the vault file is examined, **Then** none of the deleted data can be read from it.
4. **Given** a shared device-wide kind, **When** the person deletes it, **Then** the confirmation says that the other vaults
   of this device lose it too, and nothing is deleted until they confirm.
5. **Given** a kind that is in use (a download running, a message being sent), **When** the person deletes it, **Then** the
   page says so and either waits until it is free or refuses with the reason, and nothing is left half deleted.
6. **Given** the deletion fails part-way (a file that cannot be removed), **When** it ends, **Then** the page says what is
   left and why, and the kind is not shown as deleted.

---

### User Story 3 - What must stay cannot be deleted, and a new table cannot slip through (Priority: P1)

Keys, journals and the ratchet state of the chat cannot be deleted in any way, not by the page and not by another call, and
the project cannot add a table that stays on the device without saying which kind it is and whether it may be cleared:
a check fails when it does.

**Why this priority**: Deleting a protected kind breaks the app or the encryption, and a table that nobody classified is
either undeletable by accident or deletable by accident. The guarantee has to hold as the app grows.

**Independent Test**: Try to delete a protected kind by every route the app offers and check that each is refused and the
data is unchanged; add a device-local table without a classification and check that the project's checks fail.

**Acceptance Scenarios**:

1. **Given** a protected kind, **When** anything asks to delete it, **Then** it is refused and the data is unchanged.
2. **Given** a new table that stays on the device and has no classification, **When** the project's checks run, **Then**
   they fail and name the table.
3. **Given** every existing device-local table and folder, **When** the checks run, **Then** each belongs to exactly one
   kind with a class and a reason.

---

### User Story 4 - A person deletes everything that may be deleted (Priority: P3)

One action deletes every clearable kind of this vault at once, after a single confirmation that lists what will be lost, and
leaves the protected kinds alone. The kinds shared by all vaults of the device are deleted only when the person switches
them on separately, because the confirmation then has to say that other vaults lose them too.

**Why this priority**: A convenience for a person who wants the device clean, for example before handing it on. It adds
nothing the single deletions cannot do.

**Independent Test**: Run it on a vault with data in several kinds; check that the confirmation listed each loss, that every
clearable kind is empty afterwards, that every protected kind is unchanged, and that the app works.

**Acceptance Scenarios**:

1. **Given** several clearable kinds with data, **When** the person chooses to delete all, **Then** one confirmation lists
   each loss, and after it every clearable kind is empty and every protected kind is unchanged.
2. **Given** one kind cannot be deleted because it is in use, **When** the others are, **Then** they are deleted and the
   page says which one is left and why.

---

### User Story 5 - A person deletes an extension's device data at their own risk (Priority: P2)

An extension keeps data on this device that its author has not declared safe to delete (it may hold keys, protocol state
or data that exists nowhere else). The page lists it apart from what the author declared safe, marked "at own risk". The
person can still delete it, one extension at a time, after a warning that cannot be missed: it names the extension, says
that its author did not mark this data as safe to delete, that it may hold keys or data that exist only on this device and
that no other device and no backup inside the vault can bring back, and that the extension may lose data for good or stop
working until it is set up again. Nothing is deleted until the person has ticked that they understand this and then
confirmed.

**Why this priority**: It is the person's device and their data; the author's declaration must not lock them out of it.
But a wrong deletion here can cost data that exists nowhere else, so it is never part of a routine action.

**Independent Test**: Install a test extension that declares one device-local table safe and keeps another undeclared;
check that the first is a clearable kind, the second an "at own risk" kind, that deleting the second needs the ticked
warning, that "delete everything that may be deleted" leaves it unchanged, and that the extension's synced data and the
other extensions are unchanged.

**Acceptance Scenarios**:

1. **Given** an extension whose signed manifest declares some of its device-local tables safe to delete, **When** the
   person opens the page, **Then** those tables form a clearable kind of that extension, with the normal confirmation.
2. **Given** the extension's device-local tables that the manifest does not declare (or every one of them, when it
   declares none), **When** the person opens the page, **Then** they form a kind of that extension marked "at own risk".
3. **Given** an "at own risk" kind, **When** the person chooses to delete it, **Then** the warning above is shown, the
   delete button stays disabled until they tick that they understand, and nothing is deleted before they confirm.
4. **Given** the person deleted an "at own risk" kind, **When** the deletion ends, **Then** only that extension's
   device-local tables of that kind are empty; its synced data, its other kind, the other extensions and the core kinds
   are unchanged.
5. **Given** "delete everything that may be deleted", **When** it runs, **Then** no "at own risk" kind is part of the
   confirmation or of the deletion.
6. **Given** a request to delete an "at own risk" kind without the person's acknowledgement (another caller, an agent),
   **When** it arrives, **Then** it is refused and nothing changes.

---

### Edge Cases

- A kind is empty: it is listed with size zero and offers no deletion.
- The device has too little free space to compact the vault file after a deletion: the deletion says so and what it did
  and did not free, and does not leave the file damaged.
- The vault is locked: the page is not available; nothing of it can be read or deleted.
- A deletion is interrupted (the app closes, the vault locks): the kind is either deleted or still whole, never half
  deleted, and the next start finishes or says so.
- A clearable kind is needed again at once (the diagnostic log writes the next line): the app re-creates what it needs and
  the page shows the new, small size.
- A vault file is copied to another device: the device-local data goes with the file (spec 111, ADR 0001); the page there
  shows it as data of this device and lets the person delete it.
- Developer data of the extensions (development versions loaded on this device) is a kind: deleting it unloads them, and the
  confirmation says so.
- Other devices of the same vault are never affected: deleting here removes nothing there.
- An extension was removed and its data kept, or its manifest cannot be read: there is no verified declaration, so all of
  its device-local data is "at own risk" until it is installed again.
- A manifest declares a table that does not exist yet (a later migration adds it) or a table that syncs: the first counts
  once it exists, the second is ignored, because data that syncs is out of scope.
- An extension is running when one of its kinds is deleted: it is stopped first and starts again with what is left.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: A page of the settings MUST list every kind of data that stays on this device, grouped into kinds a person
  understands, each with its size, what it is for, and its class: clearable or protected.
- **FR-002**: A protected kind MUST show the reason it is protected and MUST NOT offer a way to delete it. Protected are at
  least the keys of the device and of the vault, the journals of migrations and the ratchet state of the chat.
- **FR-003**: A clearable kind MUST be deletable by the person after a confirmation that says what will be lost or redone;
  nothing MUST be deleted before they confirm.
- **FR-004**: Deleting MUST be permanent and MUST remove the data from the vault file and from the folder, not only hide it:
  no deleted data can be read from the file afterwards, including unused pages of the file.
- **FR-005**: Deleting a kind MUST leave the app working and every other kind unchanged. A kind that is in use MUST be
  waited for or refused with the reason; a deletion MUST end with the kind either deleted or whole, never half deleted.
- **FR-006**: A request to delete a protected kind MUST be refused whichever way it comes, and MUST change nothing.
- **FR-007**: Every table and every folder that stays on the device MUST belong to exactly one kind with a class and a
  reason, and a check MUST fail, naming the table or folder, when one has none.
- **FR-008**: The diagnostic log (spec 098) and the self-test results and saved reports (spec 111) MUST be kinds, clearable,
  governed by their own specs where those say more.
- **FR-009**: The page MUST show the total size of the device-local data and the size of each kind, current at the time
  the page is opened or refreshed, and the new sizes after a deletion.
- **FR-010**: One action MUST delete every clearable kind of this vault after a single confirmation that lists each loss,
  leaving the protected kinds alone, and MUST say which kind it could not delete and why. Kinds shared by all vaults of the
  device MUST be included only when the person switches them on, and the confirmation then MUST say that other vaults lose
  them too (FR-013).
- **FR-011**: The page MUST be available only while a vault is unlocked and MUST act only on the device-local data of this
  vault and on the device-wide files of this device; it MUST NOT touch data that syncs or the content of the vault, and MUST
  NOT affect other devices.
- **FR-013**: The page MUST list the device-wide files that all vaults of this device share (downloaded models, caches) too,
  marked as shared by all vaults. Deleting one MUST be preceded by a confirmation that says the other vaults of this device
  lose it too.
- **FR-012**: A deletion MUST say, when it ends, how much space it freed, and when it failed or freed less than expected,
  why.
- **FR-014**: An extension's signed manifest MAY declare which of its device-local tables are safe to delete. Those tables
  MUST form a clearable kind of that extension. A declaration that is missing, unreadable or not covered by a verified
  signature MUST count as declaring nothing.
- **FR-015**: An extension's device-local tables that are not declared safe MUST form a kind of that extension of class
  "at own risk". It MUST be deletable by the person, one extension at a time, only after a warning that names the
  extension and says that its author did not mark the data safe to delete, that it may hold keys or data that exist only
  on this device and cannot be brought back, and that the extension may lose data or stop working; and only after the
  person has explicitly acknowledged that warning. A request without that acknowledgement MUST be refused and change
  nothing. "Delete everything that may be deleted" (FR-010) MUST NOT include it, and no agent MAY delete it.

### Key Entities

- **Kind**: A group of device-local data a person can understand (for example the diagnostic log, the results of the
  self-test, the progress of the sync, the downloaded models, the unsent chat messages, the keys of this device). It has a
  name, a description, a size, a class and a reason.
- **Scope**: Whether a kind belongs to the open vault or is shared by all vaults of this device (downloaded models,
  caches).
- **Class**: Clearable (the person may delete it, and the confirmation names what is lost or redone), at own risk (an
  extension's device-local data its author did not declare safe: the person may delete it only after a clear warning they
  acknowledge, never together with other kinds), or protected (it may not be deleted, and the reason is shown).
- **Deletion**: The person's removal of a clearable kind, confirmed, permanent, leaving nothing readable in the file.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: Every table and folder that stays on the device belongs to exactly one kind with a class and a reason, for
  100 % of them; adding one without a classification fails the project's checks.
- **SC-002**: A person finds the page, sees every kind with its size, and reads the reason of a protected kind, within one
  minute and without help.
- **SC-003**: After a person deletes a clearable kind, none of its data can be read from the vault file or the folder, and
  the app and every other kind work and hold what they held.
- **SC-004**: Of a set of attempts to delete a protected kind by every route the app offers, none changes any data.
- **SC-005**: The sizes shown add up to the total shown, and after a deletion the total falls by the size of the kind,
  within the rounding of what is shown.
- **SC-006**: A deletion interrupted at any point leaves the kind either deleted or whole, in every case tested.
- **SC-007**: Deleting all clearable kinds leaves every protected kind byte for byte unchanged.
- **SC-008**: A shared device-wide kind is marked as such on the page, and its deletion is never confirmed without the
  statement that other vaults are affected, in every case tested.
- **SC-009**: No "at own risk" kind is deleted without the person's acknowledged warning, and "delete everything that may
  be deleted" leaves every "at own risk" kind byte for byte unchanged, in every case tested.

## Assumptions

- The page is a page of the general settings, not behind developer mode: only what is safe to delete can be deleted
  without more ado, and an extension's data that is not declared safe only after a warning the person acknowledges, so
  every person may use it.
- The first kinds are the diagnostic log (spec 098), the self-test results (spec 111), and the groups the device-local
  tables fall into today (for example the sync's progress, the chat's delivery state, the downloaded models, the caches,
  the logs of extensions and agents, the keys); the plan fixes the exact grouping and the class of each table.
- Protecting a kind means the app offers no way to delete it. A person can still delete the vault file itself, which is
  beyond this spec.
- A confirmation names the consequence in plain words (for example that downloaded models are downloaded again, that unsent
  messages are lost, that development versions of extensions are unloaded).
- Making a deletion leave nothing readable in the file includes compacting the file, which needs free space on the device;
  the plan decides how.
- Data that syncs and the content of the vault are out of scope; deleting data of other devices is impossible by design.
- The page shows the device-local data of the open vault and, marked as shared by all vaults of this device, the
  device-wide files that every vault uses (downloaded models, caches). A person sees the shared files from whichever vault
  is open, and deleting one affects the other vaults too, which the confirmation says.
