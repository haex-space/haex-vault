# Feature Specification: Large files from the chat go as a file share

**Feature Branch**: `docs/125-share-large-files`

**Created**: 2026-12-19

**Status**: Draft (rewritten 2026-12-22: no transfer path of its own, file shares of spec 056 instead)

**Input**: User description (operator, 2026-12-19): "wir brauchen eine möglichkeit, große dateien (mehrere
gigabyte) zwischen nutzern verschiedener vaults austauschen/senden zu können", with "einen hinweis für den nutzer,
dass so große dateien nur direkt übertragen werden können und beide vaults dafür online sein müssen". Operator,
2026-12-22: "ich überlege gerade, ob wir das wirklich brauchen, oder ob wir große dateien nicht einfach über die
dateifreigabe abhandeln sollen, so wie wir das derzeit haben".

## Background

The chat (spec 072) takes files up to 200 MiB. For a larger file it points to a file share (spec 056), which already
does the hard part: the contact's device reads the file directly from the user's device, checked on every request,
without a copy at a third party. Four gaps keep that from being a usable way to hand over a file of several gigabytes:

- **The way out of the chat is a dead end.** "Als Dateifreigabe teilen" only opens the file browser. The user has to
  find the file again and pick the contact again.
- **The recipient learns nothing.** Spec 056 leaves out telling a contact about a new file share.
- **A broken copy starts from zero.** When the connection breaks while a file is copied from another device, the
  transfer fails and its partial data is removed; "Erneut versuchen" copies everything again.
- **Nobody says that both sides must be online.**

This spec closes these four gaps and adds no second way to transfer files.

## Clarifications

### Session 2026-12-22

- Q: Does sending large files need transfer paths of its own (direct offers and the user's own storage), as the first
  version of this spec had? → A: No. Large files go through the file shares of spec 056, with three additions: share
  from the chat, a message that points to the share, and copies that continue after a break.
- Q: What is dropped with it? → A: Handing over a file while the sender is offline (over an own S3 storage), showing
  who already has the file, and an automatic end. A file share stays until the user revokes it.

### Session 2026-12-22 (planning findings)

- A picked file on Android has no path the device could read again later. HaexVault's own picker is offered there, so
  the file is picked twice (edge case, SC-001).
- FR-016 covers copies into an ordinary folder of the device. Partial data of a copy into a storage or an encrypted
  folder lies in an upload that ends with the vault; moves are left out as well.

## Terms

- **File share**, **access right**, **serving device**, **received file share**, **version mark** (Versionsstand): as
  in spec 056.
- **Chat limit**: the largest file the chat sends as a copy (spec 072 FR-034).
- **Share card**: how a message shows a file share: name, size and the actions for it. It points to the share and
  holds neither the file nor a right to it.
- **Copy**: a transfer of the file browser (spec 044) whose source is on another device: a received file share or an
  own device.
- **Partial data**: what an interrupted copy has already received.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Share a large file from the chat (Priority: P1)

Anna attaches an 8 GB holiday video in her conversation with Ben. HaexVault tells her that a file this large is not
sent as a copy: Ben reads it directly from her device, and both vaults have to be online for that. She confirms. In
the conversation appears a card with the name and the size of the video. Ben taps it and copies the video to his
laptop.

**Why this priority**: this is the request. It turns the dead end in the chat into one step and tells the recipient.

**Independent Test**: with two vaults that are contacts, attach a file above the chat limit, confirm, and open and copy
it on the other side from the card; compare a checksum.

**Acceptance Scenarios**:

1. **Given** Anna's conversation with Ben, **When** she attaches a file above the chat limit, **Then** a dialog names
   the file and Ben, says that Ben gets read access, that the file is transferred directly and that both vaults must
   be online for it, and offers "Freigeben und senden" and "Abbrechen".
2. **Given** this dialog, **When** Anna confirms, **Then** the file is shared with Ben for reading and a message with
   the share card appears in the conversation.
3. **Given** this dialog, **When** Anna cancels, **Then** nothing is shared and nothing is sent.
4. **Given** Ben received the card and Anna's serving device is online, **When** he chooses "Öffnen", **Then** the file
   opens as from the file browser (a video plays without being copied first).
5. **Given** the same, **When** he chooses "Kopieren nach…" and a folder, **Then** the copy runs as a transfer of the
   file browser, with progress.
6. **Given** Anna's serving device is not online, **When** Ben uses the card, **Then** he learns that Anna is not
   reachable and that her vault must be open for it.
7. **Given** the file is already shared with Clara, **When** Anna shares it with Ben from the chat, **Then** Ben is
   added to the existing file share and Clara's access right does not change.

---

### User Story 2 - End the access from the conversation (Priority: P2)

A week later Ben writes that he has the video. Anna ends the access right on the card, without looking for the share
in the file browser.

**Why this priority**: file shares do not end by themselves. Without this, every large file leaves a forgotten share.

**Independent Test**: end the access on the sender's card, then use the card on the recipient's side.

**Acceptance Scenarios**:

1. **Given** a share card Anna sent, **When** she chooses "Freigabe beenden", **Then** Ben's access right to this file
   share is revoked, and the file share itself is removed when nobody else has an access right to it.
2. **Given** the access was ended here or in "Meine Dateifreigaben", **When** Ben uses the card, **Then** he learns
   that the file is no longer shared, and **When** Anna looks at her card, **Then** it shows the same.

---

### User Story 3 - A copy continues after a break (Priority: P2)

Ben copies the 8 GB video on the train. The connection breaks twice, and in between Anna closes her laptop for ten
minutes. The transfer says that it is waiting for Anna's device and goes on where it stopped as soon as it is back.

**Why this priority**: a copy of several gigabytes that starts from zero after every break may never finish. It serves
every copy from another device, not only files shared from the chat.

**Independent Test**: copy a 4 GiB file from another device, cut the network at half, restore it, and check that the
copy finishes without a tap, with a correct checksum, and without reading the first half again.

**Acceptance Scenarios**:

1. **Given** a running copy, **When** the connection breaks or the serving device goes offline, **Then** the transfer
   shows that it waits for that device and continues by itself once it is reachable.
2. **Given** an interrupted copy, **When** the file on the serving device has changed meanwhile, **Then** the partial
   data is dropped, and the transfer says that the file has changed and can be started again.
3. **Given** a waiting copy, **When** Ben cancels it or Anna revokes his access right, **Then** it ends and its partial
   data is removed.
4. **Given** an interrupted copy, **When** Ben looks into the target folder, **Then** no file with the final name is
   there before the copy is complete.

---

### User Story 4 - Continue after the own vault was closed (Priority: P3)

Ben closes HaexVault in the middle of the copy. When he opens the vault the next day, the transfer is listed as
interrupted, and "Fortsetzen" goes on where it stopped.

**Why this priority**: story 3 covers breaks on the way and at the sender. This one needs transfers to outlive the
app, which they do not do today, and can follow later.

**Independent Test**: close the recipient's vault at half of a 4 GiB copy, open it, continue, compare a checksum.

**Acceptance Scenarios**:

1. **Given** a copy that was running when the vault was closed, **When** the vault is opened again on that device,
   **Then** the transfer is listed as interrupted with "Fortsetzen" and "Verwerfen".
2. **Given** such a transfer, **When** Ben chooses "Verwerfen", **Then** its partial data is removed.

---

### Edge Cases

- **Several files at once**: files above the chat limit that are attached together are shown in one dialog and get
  one card each; smaller ones attached with them stay in the input field as before.
- **Files that only together exceed the limit**: they are refused as today; the offered way out opens the same dialog.
- **Group conversations and "Notiz an mich selber"**: not covered; the way out keeps opening the file browser.
- **The contact has no confirmed HaexVault addresses**: a file share needs them (spec 056 FR-016); the dialog says so
  and does not offer to share.
- **The recipient does not have the sender as a contact with confirmed addresses**: the card says that the sender must
  be a contact and leads there.
- **A picked document without a path (Android)**: it cannot be shared, because the device must read it again later. The
  dialog says so and offers HaexVault's own picker, which needs the access to all files.
- **The file is moved or deleted on the sender's device**: as "Quelle fehlt" in spec 056 FR-022.
- **The message cannot be delivered yet**: the share exists; the message waits or is sent again as any other.
- **An older HaexVault on the recipient's side**: it shows a readable text in place of the card.
- **Too little space on the recipient's side**: as any transfer of the file browser.

## Requirements _(mandatory)_

### Functional Requirements

**Share from the chat**

- **FR-001**: When the user attaches a file above the chat limit in a direct conversation, HaexVault MUST offer to
  share it with this contact in a dialog, without asking for the file or the contact again.
- **FR-001a**: Without a chosen Blossom-Server no copy of a file can be sent. A direct conversation MUST then still offer
  to attach files and lead every one of them, whatever its size, into this dialog, which names the missing server as the
  reason. Group conversations and notes keep offering no files (spec 072 FR-038). _Added 2026-12-24._
- **FR-002**: The dialog MUST name the file, the contact and the level "Lesen", and MUST say that the file is
  transferred directly and that both vaults must be online at the same time for it. Nothing is shared before the user
  confirms.
- **FR-003**: Confirming MUST create the file share on this device under the rules of spec 056 (FR-015 to FR-018). When
  the file is already shared, the contact MUST be added to that file share; existing access rights, including a higher
  level of this contact, MUST NOT change.
- **FR-004**: After the file share exists, HaexVault MUST send a message with a share card into the conversation. If
  creating the share fails, no message is sent and the error shows as a toast.

**Share card**

- **FR-005**: The card MUST show the name and size of the file and, on the recipient's side, that the sender's vault
  must be online.
- **FR-006**: On the recipient's side the card MUST offer "Öffnen" and "Kopieren nach…", which behave as for a received
  file share in the file browser. It MUST work on each of the recipient's devices.
- **FR-007**: The card MUST NOT grant anything: the serving device checks every request as in spec 056 FR-004 and
  FR-005. A card MUST only be able to point to a file share of the vault that sent the message.
- **FR-008**: HaexVault MUST contact the sender's devices only when the user uses the card (spec 056 FR-029), not when
  the message arrives or is shown.
- **FR-009**: When the serving device is not reachable or the file is no longer shared, using the card MUST say which
  of the two it is, as far as spec 056 FR-009 lets the recipient know.
- **FR-010**: On the sender's side the card MUST offer "Freigabe beenden", which revokes this contact's access right,
  and removes the file share when no access right is left. The card MUST show when the access has ended. Ended on
  another own device than the serving one, the file share stays, and the card MUST say that the access ends only once
  the serving device is online (spec 056 FR-026).
- **FR-011**: A recipient whose HaexVault does not know share cards MUST see a readable text instead.

**Continue a copy**

- **FR-012**: A copy into an ordinary folder on this device that is interrupted by a broken connection or an
  unreachable serving device MUST wait and continue by itself from the partial data once the device is reachable,
  while the vault stays open. The transfer MUST show what it waits for and stay cancellable. Other destinations MUST
  either recover their write session safely or stop without exposing a partial file and allow a safe retry; they MUST
  NOT leave a remote or encrypted write session idle while waiting for the source.
- **FR-013**: Before continuing, HaexVault MUST bind the resumed range read to the same source version that was checked
  when the copy began. A strong version mark and a version-bound read are required. If the source or peer cannot
  provide both, HaexVault MUST drop the partial data, restart from zero, and tell the user that the copy restarted.
  If the source changed, it MUST drop the partial data and say that the file has changed.
- **FR-014**: Partial data MUST never appear under the final name, and MUST be removed when the copy is cancelled, the
  access right is revoked or the file has changed.
- **FR-015**: Continuing a supported local-folder copy MUST read at most 8 MiB again per break.
- **FR-016**: A copy into an ordinary folder of this device that was interrupted by closing the vault MUST be listed on that device after the next opening,
  with "Fortsetzen" and "Verwerfen". Partial data that is not continued within 30 days MUST be removed.
- **FR-017**: FR-012 to FR-016 MUST hold for supported copies from own devices as well as from received file shares.

**Platforms**

- **FR-018**: All of this MUST work on Linux, Windows, macOS and Android; a gap on one platform is a defect.

### Key Entities

- **Share card**: part of a message: which file share of the sender's vault it points to, and the name and size to
  show.
- **Interrupted copy**: what a device needs to continue a copy: source, target, version mark and partial data. It
  stays on that device and is not synchronised.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: From picking a large file in a conversation to the sent card, the user needs one confirmation and does
  not pick the file or the contact a second time (on Android the file is picked again, see Edge Cases).
- **SC-002**: The recipient gets from the message to a running copy without opening the file browser first.
- **SC-003**: A 20 GiB file copied into an ordinary local folder from another device with three breaks arrives with a correct checksum, and at most
  24 MiB are transferred twice.
- **SC-004**: After a break, a copy continues within 30 seconds of both devices being online again.
- **SC-005**: After "Freigabe beenden", no further request of that contact for the file is answered once the serving
  device knows of the change.

## Assumptions

- **No copy for later pickup.** The sender's vault must be open while the recipient opens or copies the file. Handing
  over a file through an own S3 storage can become a spec of its own if it is needed.
- **Direct conversations only.** In a group, not every member has to be a confirmed contact of the user, so a share
  would reach only some of them.
- **Sharing in the file browser sends no message.** Telling a contact about any new file share stays out of scope, as
  in spec 056.
- **Android in the background**: spec 056 has no background service. A copy that the system stops continues under
  FR-012 or FR-016.
- **Order of delivery**: stories 1 and 2 first, story 3 next, story 4 last.
