# Feature Specification: Send large files to contacts in the chat

**Feature Branch**: `docs/125-large-file-send`

**Created**: 2026-12-19

**Status**: Draft

**Input**: User description (operator, 2026-12-19): "wir brauchen eine möglichkeit, große dateien (mehrere
gigabyte) zwischen nutzern verschiedener vaults austauschen/senden zu können". Follow-up (operator, same day):
"allerdings brauchen wir noch entsprechend einen hinweis für den nutzer, dass so große dateien nur direkt übertragen
werden können und beide vaults dafür online sein müssen".

## Background

Two specs move files between vaults today, and neither sends a file of several gigabytes:

- **The chat (spec 072)** sends a file as a copy over a Blossom-Server, encrypted with a key of its own (FR-030 to
  FR-038). It accepts files up to 200 MiB (FR-034) and refuses anything larger, offering a file share instead. Public
  Blossom-Servers do not take files of several gigabytes, so raising the limit is no way out.
- **File shares (spec 056)** give a contact live access to a folder or a single file on one of the user's devices,
  over a direct connection between the devices (`haex-files/1`, read in ranges). That is access, not sending: the
  user has to create a share, grant it, and later remember to revoke it; the recipient browses for the file; nothing
  arrives in the conversation, and nothing tells either side when the file has been received.

This spec closes the gap inside the chat: a file over the chat limit is still attached like any other file, and it
travels another way. By default it goes **directly** from the sender's device to the recipient's devices, which
needs both sides online at the same time. A user who has set up an own S3-compatible storage (spec 038) may instead
send it **over that storage**, so the recipient can pick it up later while the sender is offline.

## Clarifications

### Session 2026-12-19

- Q: How do large files reach a recipient in another vault? → A: Directly from device to device by default (the
  sender's device must be reachable, an interrupted transfer resumes); a user with an own storage may instead put the
  file encrypted there, so the sender may go offline and the recipient picks it up later.
- Q: Where are large files sent and received? → A: In the chat, like any attachment: a file over the chat limit takes
  the large-file path instead of being refused; the recipient sees a card with progress in the message. The file
  browser gets "Senden an…".
- Q: What does the user learn about the direct path? → A: A notice that such large files are transferred only
  directly and that both vaults must be online for it, shown on the direct path only (FR-010, FR-011). The storage
  path stays in this spec, as a choice for users with an own storage.

## Terms

- **Chat limit**: the largest file the chat sends over a Blossom-Server (spec 072 FR-034: 200 MiB, or the server's
  lower limit).
- **Large file**: a file above the chat limit.
- **Direct transfer**: a large file that the recipient's device reads from the sending device over a connection
  between the two devices, directly or through an iroh-Relay, as spec 056 reaches a contact's device.
- **Storage transfer**: a large file that the sending device encrypts and uploads to the user's own storage, and
  that the recipient's device downloads from there through a time-limited download address.
- **Sending device**: the device on which the user attached the large file. For a direct transfer it is the only
  device that serves the file.
- **Offer**: the time during which a large file can be downloaded: for a direct transfer while the sending device
  keeps offering it (FR-014), for a storage transfer while the file is on the storage (FR-024).
- **File card**: how a large file appears in a message: name, size, path (direct or storage), state and progress,
  and the actions that fit the state.
- **Online** (for a vault): HaexVault is running with that vault open on at least one device that takes part. A
  locked or closed vault is not online; a vault session ends with its process (spec 013).

_Not to be confused_: a direct transfer is not a **file share** (spec 056): it has no access right to grant or
revoke, covers exactly one file and one message, and ends by itself.

## Relation to existing specs

- **Spec 072** (unified chat): a large file is an attachment of a message like any other; FR-034's refusal of files
  over the limit is replaced by this spec (FR-001). Received files, opening, "Speichern unter", the automatic download
  limit (FR-036), progress and retry (FR-037) keep their meaning; this spec says where large files differ.
- **Spec 056** (file shares): the direct transfer reaches the contact's device the same way and with the same check of
  the contact's vault identity, but it is not a file share and does not appear in "Meine Freigaben".
- **Spec 038** (storage connections): the storage transfer uses a storage the user has set up there; credentials stay
  in the password manager and never leave the user's devices.
- **Spec 048** (encrypted folders): a large file downloaded into the vault is kept in the chat file folder, as spec
  072 FR-031 says.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Send a large file directly to a contact (Priority: P1)

Anna wants to send Ben an 8 GB video of their holiday. She attaches it in their conversation like any photo. Below
the attachment HaexVault tells her that a file this large goes directly from her device to Ben's and that both have
to be online for it. She sends the message. Ben, who has HaexVault open, sees a file card with the name and the size
and taps "Herunterladen". The progress shows on both sides. When it is done, Anna's card says that Ben has the file.

**Why this priority**: this is the request. Without it, a file of several gigabytes cannot be sent between vaults at
all, and everything else in this spec builds on the file card and the direct path.

**Independent Test**: on two vaults that are contacts, both open, send a 4 GiB file from one to the other, download
it, compare a checksum, and watch both cards.

**Acceptance Scenarios**:

1. **Given** Anna attaches a file larger than the chat limit, **When** the attachment shows before sending, **Then**
   it shows the notice that the file is transferred directly and that both vaults must be online, and no refusal.
2. **Given** Anna sent a large file and Ben's vault is open, **When** Ben taps "Herunterladen" on the file card,
   **Then** his device reads the file from Anna's sending device, both cards show progress, and Ben's file is checked
   against the size and fingerprint the message carries before it is kept.
3. **Given** a finished download, **When** Anna looks at her message, **Then** her card shows which recipients have
   the file.
4. **Given** Ben received the file, **When** he taps it, **Then** it opens as any received chat file (spec 072 US3
   scenario 4).
5. **Given** a file at or below the chat limit, **When** Anna attaches it, **Then** nothing changes: it goes over the
   Blossom-Server as before and shows no notice.

---

### User Story 2 - A direct transfer survives interruptions (Priority: P1)

Ben starts downloading the 8 GB file on his laptop on the train. The connection drops twice, and later Anna closes
HaexVault for the night. Ben's card says that Anna is not reachable at the moment and that the download continues as
soon as she is online again. The next morning Anna opens her vault; Ben's download continues where it stopped,
without starting over.

**Why this priority**: a transfer of several gigabytes that has to start again after every break is useless on
real networks and phones. It is part of the minimum that makes story 1 usable.

**Independent Test**: start a 4 GiB transfer, cut the network, close and reopen the sender's vault, close and reopen
the recipient's vault; the transfer finishes with a correct checksum and less than a few MiB read twice per break.

**Acceptance Scenarios**:

1. **Given** a running download, **When** the connection breaks, **Then** the recipient's device retries by itself and
   continues from the last part it confirmed.
2. **Given** a running download, **When** the sender's vault goes offline, **Then** the recipient's card says that the
   sender is not reachable and that the download continues once the sender is online, and the download continues by
   itself when the sending device becomes reachable again.
3. **Given** a running download, **When** the recipient closes the vault and opens it again, **Then** the download
   continues where it stopped, without a new tap.
4. **Given** a running download, **When** the recipient taps "Abbrechen", **Then** the download stops, the partial
   data is removed, and the card offers "Herunterladen" again while the offer lasts.

---

### User Story 3 - The sender ends or keeps an offer (Priority: P2)

Anna sent the file to a group of five. Three have downloaded it after a week; she does not want her laptop to keep
the offer open forever. Her card shows who has the file and when the offer ends. She can stop offering it at any time.
If she moves or changes the original file, the offer ends and the recipients learn why.

**Why this priority**: without an end, a direct offer stays an open door on the sending device and a source of
"why does this not arrive" questions. It builds on stories 1 and 2.

**Independent Test**: send a large file into a group, let some members download it, stop the offer, and check that the
others see "Nicht mehr verfügbar" and cannot start a download; repeat with a changed original file.

**Acceptance Scenarios**:

1. **Given** a direct offer, **When** every device of every recipient that started a download has finished it and
   no recipient remains who has not downloaded it, or the offer reaches its end (FR-014), **Then** the sending device
   stops offering the file and the card says so.
2. **Given** a direct offer, **When** Anna taps "Nicht mehr anbieten", **Then** the sending device stops serving it at
   once, running downloads end, and recipients see "Nicht mehr verfügbar".
3. **Given** a direct offer, **When** the original file is changed, moved or deleted on the sending device, **Then**
   the offer ends, Anna's card says why, and the recipients' cards say that the file is no longer available.

---

### User Story 4 - Send over the own storage so the recipient can pick it up later (Priority: P2)

Anna has set up her own S3-compatible storage. She attaches a 6 GB file to a message to Ben, who is offline. HaexVault
offers her the choice: send it directly (both must be online) or over her storage (Ben can pick it up within seven
days, also while Anna is offline). She chooses the storage; her device encrypts and uploads the file, and the card
tells her when she may go offline. Two days later Ben opens his vault and downloads the file from the storage while
Anna's laptop is off. Once Ben has it, Anna's vault removes the file from her storage.

**Why this priority**: it removes the main limit of the direct path for users who have a storage, but only those
users benefit, and it needs a storage set up first.

**Independent Test**: with an S3-compatible storage set up on the sender's side, send a large file over it, close the
sender's vault, download on the recipient's side, compare a checksum, open the sender's vault again and check that the
object is gone from the storage.

**Acceptance Scenarios**:

1. **Given** Anna has a storage that can be used for large files (FR-020), **When** she attaches a large file,
   **Then** she chooses between "Direkt senden" with the notice of FR-010 and "Über meinen Speicher senden" with the
   time the recipient has to pick it up.
2. **Given** Anna chose the storage, **When** her device uploads the file, **Then** the file is encrypted before it
   leaves her device, her card shows the upload progress, and the message is delivered once the upload is complete.
3. **Given** the upload is complete, **When** Anna closes her vault, **Then** Ben can still download the file during
   the offer, and his card shows no notice that Anna must be online.
4. **Given** every device that received the message confirmed it has the file, or the offer ended, **When** Anna's
   vault is next online, **Then** it removes the file from the storage.
5. **Given** Anna has no storage that can be used for large files, **When** she attaches a large file, **Then** she is
   offered no choice and sees the direct path's notice only.

---

### User Story 5 - "Senden an…" from the file browser (Priority: P3)

Anna finds a large file in the file browser and chooses "Senden an…". She picks Ben from her conversations; the
conversation opens with the file attached, and from there it goes like story 1 or story 4.

**Why this priority**: a convenience. Large files usually live in the file browser, but attaching from the chat works
without it.

**Independent Test**: in the file browser, choose "Senden an…" on a large and on a small file and check that each
opens the chosen conversation with the file attached and the right notice.

**Acceptance Scenarios**:

1. **Given** a file in a local source of the file browser, **When** Anna chooses "Senden an…" and a conversation,
   **Then** the conversation opens with the file attached, not yet sent.
2. **Given** a large file, **When** the conversation opens, **Then** the attachment shows the same notice or choice as
   when attached in the chat.

---

### Edge Cases

- **The recipient has too little space**: before a download starts, the recipient's device compares the size with
  the free space at the target; when it does not fit, it asks before starting (a confirmation, not an error).
- **Phone on mobile data**: a large file is never downloaded automatically (FR-031); a download started by tap on
  mobile data asks once before it starts.
- **Group conversations**: every member may download the file; the sending device serves several downloads at once
  (FR-016), and the sender's card lists who has it.
- **The sender's own other devices**: they receive the message like any message of spec 072 and may download the file
  like a recipient while the offer lasts.
- **A recipient device added later**: a device added to a recipient's vault after the offer ended does not get the
  file; during the offer it may download it like the others.
- **A blocked contact or a request**: a large file in a conversation that is still a request (spec 099) is not
  downloaded until the request is accepted; a vault that is blocked or no longer a contact cannot read it from the
  sending device.
- **The vault is locked while serving or downloading**: serving and downloading stop; they continue after the next
  opening (story 2) as long as the offer lasts.
- **Two downloads of the same file on one device**: a second tap shows the running download; it does not start
  another.
- **A picked document without a path (Android)**: a direct offer needs a file the sending device can read again
  later; when the system does not keep the access, HaexVault says so before sending and offers the storage path, if
  there is one.
- **The storage refuses or is full**: the upload stops with the storage's reason as a toast; the card offers "Erneut
  versuchen" and "Direkt senden".
- **An Android picked document loses access during a storage upload**: if the vault closes or the app restarts and
  Android no longer grants access to the picked document, HaexVault asks Anna to pick the file again before resuming;
  it restarts the upload because it cannot read the remaining parts. This is the exception to FR-023 for a source
  that the device no longer lets HaexVault read; the vault does not stage a copy of the original file.
- **Clock or expiry**: a recipient who opens the card after the offer ended sees "Nicht mehr verfügbar" and no
  download button.

## Requirements _(mandatory)_

### Functional Requirements

**Attaching and choosing the path**

- **FR-001**: A file above the chat limit MUST be accepted as an attachment and sent as a large file; spec 072 FR-034
  no longer refuses it. Files at or below the chat limit MUST go over the Blossom-Server as before. Large files use
  the direct or own-storage path regardless of whether a Blossom-Server is chosen (spec 072 FR-038).
- **FR-002**: A large file MUST go as a direct transfer unless the user chooses the storage transfer (FR-020).
- **FR-003**: When the user has a storage that can be used for large files, attaching a large file MUST let the user
  choose between the direct transfer and the storage transfer before sending; the last choice is preselected.
  Without such a storage there is no choice.
- **FR-004**: A message with a large file MUST carry the file's name, size, type, a fingerprint of its content, the
  path (direct or storage), the end of the offer and what the recipient needs to download it, encrypted like any
  message of spec 072.
- **FR-005**: The recipient's device MUST check every downloaded large file against the size and the fingerprint
  before keeping it; a file that does not match is discarded and the card says that the transfer failed.
- **FR-006**: A large file MUST be possible in direct conversations, in group conversations and in the own notes
  ("Ich"), with the same behaviour.

**Notice of the direct path**

- **FR-010**: Before sending, an attached large file that goes as a direct transfer MUST show a notice that large
  files are transferred only directly and that both vaults must be online at the same time for it. It is a standing
  note at the attachment, not a dialog and not a toast.
- **FR-011**: On the recipient's file card of a direct transfer, the same fact MUST be visible: the file comes
  directly from the sender's device, and the sender must be online. While the sending device is not reachable, the
  card MUST say so and that the download continues once the sender is online.
- **FR-012**: On the sender's file card of a direct transfer, HaexVault MUST show that the offer needs this device
  online with the vault open, as long as at least one recipient has not finished.

**Direct transfer**

- **FR-013**: For a direct transfer, the sending device MUST serve the file from its original place, without a copy,
  and only to the devices of the message's recipients and the user's own devices, checked by the vault identity as
  spec 056 checks a contact.
- **FR-014**: A direct offer MUST end when every device that started a download has finished it and no recipient is
  left who has not downloaded it, or after 30 days, or when the sender ends it ("Nicht mehr anbieten"), or when the
  original file is changed, moved or deleted, whichever comes first.
- **FR-015**: A download MUST continue from the last confirmed part after a broken connection, a closed or locked
  vault on either side, or a standby, without a new tap, as long as the offer lasts; per break, no more than 8 MiB may
  be read again.
- **FR-016**: The sending device MUST serve at least five downloads of large files at the same time.
- **FR-017**: Serving and downloading MUST NOT hold a file in memory beyond a few parts, so a phone can send and
  receive the same files as a desktop.
- **FR-018**: The file card MUST show whether the connection is direct or goes through an iroh-Relay.

**Storage transfer**

- **FR-020**: A storage can be used for large files when it can hand out a time-limited download address that needs
  no credentials and is reachable by the recipient's devices (S3-compatible storages of spec 038 that support it).
  The settings MUST let the user pick such a storage for large files, or none (the default). A storage that cannot
  do this MUST NOT be offered.
- **FR-021**: For a storage transfer, the sending device MUST encrypt the file with a key of its own before it leaves
  the device and upload it; credentials MUST NOT leave the user's devices, and the message MUST carry only the
  download address and the key.
- **FR-022**: The message of a storage transfer MUST be delivered once the upload is complete; the sender's card MUST
  show the upload progress and then that the sender may go offline.
- **FR-023**: An interrupted upload MUST continue from the last confirmed part after a break or a reopened vault.
  If Android no longer grants access to a picked document after the vault closes or the app restarts, the user MUST
  pick the file again and the upload restarts from the beginning.
- **FR-024**: A storage offer MUST last as long as the download address is valid, seven days unless the storage allows
  less; the card names the end. Once every device that received the message confirmed it has the file, or when the offer
  ended, the sender's vault MUST remove the file from the storage when it is next online.
- **FR-025**: The recipient's file card of a storage transfer MUST NOT show the notice of FR-011.

**Receiving**

- **FR-030**: Downloading a large file MUST store it in the chat file folder (spec 072 FR-031); "Herunterladen nach…"
  MUST let the recipient write it as a plain file to a place they pick instead, without a second copy in the vault.
- **FR-031**: A large file MUST never be downloaded automatically; it is downloaded on tap, on the device where the
  user taps. On Android on mobile data the first tap MUST ask before it starts.
- **FR-032**: Before a download starts, the recipient's device MUST compare the size with the free space at the
  target and ask before starting when it does not fit.
- **FR-033**: Every file card MUST show the state (waiting, sender not reachable, downloading with progress, done,
  failed with the reason, no longer available) and the actions of that state (Herunterladen, Herunterladen nach…,
  Abbrechen, Erneut versuchen, Öffnen); errors of an action show as a toast (DESIGN.md feedback rules).
- **FR-034**: The sender's file card MUST show, per recipient, whether they have the file.

**File browser**

- **FR-040**: The file browser MUST offer "Senden an…" on a file in a local source; it opens a chosen conversation
  with the file attached, not yet sent, and the attachment behaves as in FR-001 to FR-010.

**Platforms**

- **FR-050**: Sending and receiving large files MUST work on Linux, Windows, macOS and Android with the same
  behaviour; a gap on one platform is a defect. On Android, a running transfer MUST continue while the app is in the
  background as long as the system allows it, and continue after the next opening otherwise.

### Key Entities

- **Large file offer**: one large file of one message: the message, the file's name, size, type and fingerprint, the
  path (direct or storage), the sending device, the original place (direct) or the storage object (storage), the end of
  the offer and its state (offered, ended and why).
- **Download**: one device's download of one offer: the target (chat file folder or a picked place), the confirmed
  part, the state and the reason of a failure. It lives on the downloading device only.
- **Receipt**: that one device of one recipient has the file; it lets the sender's card show who has it and lets the
  sender end the offer (FR-014, FR-024).
- **Storage for large files**: the setting that names one storage of spec 038, or none.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A 4 GiB file sent between two desktops in one wired gigabit network arrives complete and checked in
  under 3 minutes after the recipient taps "Herunterladen".
- **SC-002**: A 20 GiB file can be sent directly from a desktop to an Android phone and arrives with a correct
  checksum.
- **SC-003**: After a break of the connection or a closed vault on either side, a download continues within 30 seconds
  of both devices being online again, and reads at most 8 MiB again per break.
- **SC-004**: While sending or receiving a 20 GiB file, the app's memory grows by no more than 128 MiB on either side.
- **SC-005**: In a test with five people who have not used the feature, all five can say after sending a large file
  directly that both sides must be online, without being told.
- **SC-006**: A file sent over the own storage can be downloaded while the sender's vault is closed, and is gone from
  the storage at the latest the first time the sender's vault is online after the offer ended.

## Assumptions

- **Only the sending device serves a direct transfer.** Other devices of the sender's vault do not hold the file and
  do not serve it; a user who wants the file available from another device sends it from there.
- **The original file is not copied.** Copying several gigabytes into the vault would double the space used; the
  offer ends instead when the original changes (FR-014). The fingerprint is computed once before sending, which takes
  a moment for a big file; the attachment shows that it is being prepared.
- **WebDAV and SFTP storages (spec 050) cannot be used for large files**, because they cannot hand out a download
  address without the user's credentials, and credentials never leave the user's devices. A provider whose S3 offering
  does not allow such addresses (as some low-cost providers restrict) is not offered either.
- **Seven days** is the longest a time-limited S3 download address is valid; renewing an expired storage offer is not
  part of this spec, the sender sends the file again.
- **The 30-day end of a direct offer** follows the 30 days after which spec 072 FR-035 removes an unconfirmed chat
  file from a Blossom-Server.
- **No upper size limit** is set beyond the free space on the recipient's side and what the file system of each side
  can hold.
- **Pausing large downloads to save mobile data** in general is a separate future topic; this spec only asks before a
  download on mobile data starts (FR-031).
- **iOS** stays out until an Apple licence exists; the platforms of FR-050 are those built today.
