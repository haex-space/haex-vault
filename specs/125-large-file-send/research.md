# Research: Large files from the chat go as a file share

Findings from the code are at `main`, `cedaa05db`. "R" numbers are referenced from `plan.md`, `data-model.md` and the
contracts.

## R1. The share card is a field of its own beside the attachments

**Decision**: `MessageBody` (`chat/peer/envelope.rs`) gains `fileShares`, left out when empty. Decode each entry as
raw JSON first, then parse each entry separately as `FileShareRef`; an entry that fails to parse or validate is
discarded without failing the rest of the body. The message's `text` holds a readable sentence with the file's name and
size and the hint that a newer HaexVault is needed. A build that knows `fileShares` shows the valid cards and not this
text when at least one valid card remains.

**Why**: `Attachment` is a tagged enum without a fallback. A build of today that meets an unknown `kind` cannot decode
the envelope and drops the whole message, so a new attachment kind would break FR-011. Unknown fields of
`MessageBody` are ignored by serde, so an old build shows the text. A typed `Vec<FileShareRef>` would make one
malformed element fail deserialization of the whole body and lose its text too.

**Alternatives**: a new `Attachment` kind (dropped by old builds); a link in the text (the card's state and actions
would hang on text recognition).

## R2. Stored as rows of `chat_attachments`

**Decision**: one row per card with `kind = 'share'`, `name`, `mime`, `size`, and two new columns `share_id` and
`share_device`. The row ids go on counting after the message's file attachments.

**Why**: the listing, deletion with the conversation and the sync to own devices exist for this table. Every query of
the download path filters `kind = 'file'` already (`transfers/download.rs`, `transfers/viewing.rs`), so a card is never
downloaded from a Blossom-Server.

**Cost**: a migration, and `HAEX_TRIGGER_VERSION` rises because the table is tracked. `identity/migrations.rs` is at
490 lines, so the new migrations register themselves from a file of their own, as `brain::migration::register` does.

## R3. Sharing and sending are one transaction

**Decision**: a command `chat_peer_share_files` resolves the paths first, then grants and queues the message in one
write. Granting is a new additive function in `files/share/grant.rs` beside `save_from`.

**Why**: `save_from` replaces all access rights of a share. A window that reads them, adds one and saves could drop a
right given on another device in between, and could lower a level (FR-003). One transaction also gives FR-004: no
message without a share. The command's idempotency key works as in `chat_peer_send`.

## R4. The chosen file must have a path

**Decision**: on a desktop the system dialog returns a path, which is the share's path. On Android it returns a
`content://` address. The dialog then says that HaexVault needs lasting access to share a file, and offers
HaexVault's own picker (`FilesFolderPicker` with `allowFiles`), which works with the all-files access of spec 043.
Without that access the dialog leads to the existing request for it (`FilesAllAccess`).

**Why**: a share is served later, from another process start on. The address of a document provider may be gone by
then, and `files/picked.rs` rules out deriving a path from it.

**Consequence**: on Android the file is picked twice. SC-001 holds for desktops; the spec names the exception.

## R5. Using a card asks the contact's devices and tells three answers apart

**Decision**: `chat_share_resolve` takes the card's id, finds the sender's contact, runs the query of
`files/peer/contacts.rs` for the one device the card names, and answers `ready` (storage id and path), `unreachable`, `notShared` or `noContact`. The query
notes whether the device answered, refused or was not reached, instead of dropping the reason. The contact's other
devices are not asked, so none of them delays the answer or counts as "not shared".

**Why**: the query already writes the received share, which transfers and viewer need. A device that serves this vault
nothing closes in the handshake, and `dial_error` maps that to `MissingRight`, not to `Network`. So "no longer shared"
and "not reachable" can be told apart, without the serving device saying more than today.

**Limit**: the refusal carries no reason (spec 056 FR-009), and a connection that breaks during the handshake looks the
same. The command therefore dials a refusing device a second time before it answers `notShared`.

**Path**: the file's name on the disk may differ from the share's name, so the command lists the share's root. For a
share of a single file the serving device answers that from the file itself. Reading the folder around it, as before,
failed for a folder with more entries than a listing takes.

**A file that is gone** at the sender counts as `notShared`: the device answers, but there is nothing to open.

## R6. A copy waits inside the reader

**Decision**: a new `ResumingRead` (`files/transfer/remote_resume.rs`) wraps a read from another device into an
ordinary local folder. It counts the bytes it handed out. When the stream breaks, it waits, asks for a strong source
version mark again, compares it with the one from the start, and requests the remaining range using a version-bound
read that the serving device checks before opening the same source handle. If the source cannot provide a reliable
mark or version-bound read, the partial data is dropped, the transfer starts again from zero and says so (FR-013).
The new read operation is capability-gated; an older serving app gets the existing non-resuming read path after a restart. Remote
storage and encrypted-folder targets keep their existing transfer behavior; the new waiting state is not used while a
provider upload session is idle.

**Why**: the local part file stays because the transfer has not returned. At most the bytes on the way are read twice
(FR-015). A version-bound ranged read is needed to close the gap between checking the mark and asking for the next
range; otherwise a file changed between those requests could produce a copy with an old prefix and a new suffix.

**When it waits, when it stops**:

| Answer                                               | What happens                                    |
| ---------------------------------------------------- | ----------------------------------------------- |
| `Network`, `TimedOut`                                | Waits and tries again                           |
| `MissingRight`                                       | Tries once more after the next wait, then fails |
| `Protocol` (the device cannot read its source)       | Waits; fails after 20 tries without a byte      |
| `NotFound`                                           | Fails                                           |
| `Conflict` (the source changed)                      | Drops the partial data and fails                |
| No strong mark, or version-bound read is unsupported | Drops the partial data and starts from zero     |

A device that answers but cannot read its source (its cloud storage is away, or refuses the credentials) is not a
device out of reach. That may pass, but it need not, so the wait has an end. An older serving app does not have the
bound read; there the two still look alike.

The second try for `MissingRight` is there because a connection that breaks during the handshake looks like a refusal.

**Waits**: 1, 2, 4, 8 and then every 15 seconds, checked for cancel every 50 ms. With at most 15 seconds between two
tries, SC-004 (30 seconds) leaves room for the dial.

**Only for transfers of the window**: file sync rules (`sync_copy.rs`) and agents (`agent/exec_write.rs`) run the same
code and must not wait for hours. Waiting is a field of `Hooks` that only the window's transfers set; without it the
behaviour is today's.

**Alternatives**: keep the part file and resume in `retry` (needs bookkeeping for each target and a person's tap);
longer `RETRIES` (cover the start of a call only, not a stream that breaks).

## R7. Resume only with a reliable, bound version mark

**Decision**: a partial copy is resumable only when the source supplies a reliable mark and the serving side can bind
the requested range to that mark. A local file uses its size, nanosecond modification time and inode and is read from
the handle that was checked. A remote storage's ETag is accepted only if that provider documents it as a strong content
version and can apply it as a conditional read. SFTP's size and second-resolution modification time are not enough.
When a provider cannot give that guarantee, the app discards the partial data, starts again from zero and says so.

A file system may round times (FAT to two seconds), so a write shortly after the last one can keep the same time. The
mark of a local file therefore counts only once its last change is at least three seconds old; a younger file is served
without a mark, and so is one dated before 1970. A bound read of a local file looks at the mark again before it gives
its last bytes, so a file changed in place while it is read fails instead of ending as a mix. The first read already
returns the mark (`ReadVersion` without `expected`), so a folder of many small
files costs no extra round trip.

**Why**: an authenticated and encrypted connection does not prevent the source file from changing between range reads.
The expected mark is checked by the serving side as it opens the range; comparing only two separate `Stat` requests
leaves a race.

**The name at the target**: a copy may wait for hours, so a name that was free when it began can be taken at the end.
The finished part file takes the name only if it is still free; otherwise the transfer asks as for any taken name.
Without hard links (FAT, the shared storage of Android) the check comes just before the rename.

**Compatibility**: clients use the version-bound read only when the serving device advertises it. If it does not, the
copy can still use the existing read operation from byte zero, but it cannot resume a partial copy safely.

## R8. Continuing after the vault was closed needs a stored checkpoint

**Decision**: a device-local table keeps, for a copy from another device into an ordinary folder of this device, the
source, the target, the list of files, how many are done, and for the current one its part file, strong version mark
and checkpoint. The checkpoint is written after `sync_data`, every 8 MiB. Before final rename, the completed part is
hashed and a durable finalization record stores its destination path, size and SHA-256. Continuing cuts an incomplete
part file to the checkpoint and starts `ResumingRead` there.

**Why a checkpoint and not the length of the part file**: after a power loss the file can be longer than what reached
the disk. 8 MiB between two checkpoints is what FR-015 allows.

**Finalization recovery**: after a crash, a missing part file plus a destination that matches the recorded size and
SHA-256 means the atomic rename succeeded; the app marks that item done. A missing destination retries the rename. A
destination that does not match is treated as a real name conflict and is never silently skipped or overwritten.

The part file is hashed while it is written; a continued copy hashes what is there once before it goes on. A name that
is taken when the copy goes on asks again: the earlier answer was for what was there then. Another name the user had
chosen just before the end is kept. A part file without a usable
checkpoint starts again from zero, and the transfer says so (FR-013). The same goes for one whose bytes up to the
checkpoint do not have the hash noted with it: it lies in an ordinary folder, where others can change it. For the same
reason it is opened without following a link, nothing of it is changed before its hash was compared, and a file that
starts again gets a newly created part file. A part file with a second name (a hard link) starts again too: its bytes
are shared with a file that is not the copy's own.

A row counts a file as done only after the folder it lies in was synced, so a power loss cannot keep the row and lose
the name. Windows and some file systems offer no such call; there the name is as safe as the system makes it.

A part file that was complete when the vault closed only gets its name; the source is not asked again. It is the file
as it was read, bound to one version all along, just as if the rename had come a moment earlier.

**One action at a time**: "Fortsetzen", "Verwerfen" and the sweep after 30 days each take the copy for themselves
before they read its row, so none of them deletes what another has begun.

**A target that is not there**: its drive may only be unplugged, with the part file on it. The sweep and a copy that
ends then keep the row, so the partial data can still go later. "Fortsetzen" is refused, instead of making the folder
anew where the drive belongs. A running copy makes only folders below its target for the same reason; when the target
goes away under it, it fails and keeps the row. A target that leads to another folder now, as through a new link, is
refused in the same way. Only "Verwerfen" forgets it, as the folder may be
deleted for good. The sweep looks at the age again once it has taken the copy: it may have gone on since.

**A part file that cannot be deleted**: a copy that no longer needs it, because its file was left out or has its name
already, fails with that reason and keeps its row. Without the row nothing could find the part file again. When the
failed transfer is dismissed, or a cancelled one has ended, the copy is listed as interrupted again. For the same reason
a closing vault keeps only a part file its row names: if that could not be written, the file starts again later.

**Room for the rest**: the part file counts with the bytes it takes up now, not with its checkpoint, and a file that
has its name already counts as complete only when its hash matches.

**Why the stored list**: listing the folder again could give another order, and finished files would ask about taken
names.

**Closing the vault and cancelling look the same to a transfer today** (one child token). The manager tells them apart
by the gate's own token: closed means keep the part file and the row, cancelled means remove both. A copy the user
cancelled stays cancelled when the vault closes before its transfer has ended.

**Limits**: copies into a storage or an encrypted folder are not listed after closing. Their partial data lies in an
upload at the provider, which today is dropped when the vault closes. Moves are left out too: spec 044 removes the
source file by file, and continuing one is a decision of its own.

## R9. Progress of a copy started in the chat

**Decision**: the conversation shows `FilesTransferBar` with a new option that limits it to the transfers of its own
tab. The state `waiting` joins `running`, `paused` and `failed`.

**Why**: name conflicts, cancel and failure already live in this bar. The transfers of all tabs share one store, so the
file browser shows the same copy.

## R10. Ending the access from the card

**Decision**: the card revokes the conversation vault's grant and deletes the share only if it has no grants after
that revocation, in one database transaction. It must not call `files.shares.revoke` and `files.shares.delete` as two
separate actions: another device could add a grant between them and have it deleted. The listing of messages joins the
access right of the conversation's vault, so the card knows whether it still exists, also after a change in "Meine
Dateifreigaben". The conversation reloads on changes of `haex_file_share_grants`.

**Why**: access-right revocation is valid immediately on the serving device; deleting an empty share is part of that
same write, so concurrent grants are preserved.

**On another own device** the revocation only counts once the serving device has seen it. Deleting the share there
would also delete `changed_at` and `served_at`, the only sign that it has not. So only the serving device deletes an
empty share; elsewhere it stays, and the card says `ending` until the serving device confirmed the change. The empty
share is then left in "Meine Dateifreigaben".

**What stays open**: the serving device deletes the empty share while another own device, not yet synced, gives
someone else access to it. The deletion wins and that access is lost, as when a share is deleted in "Meine
Dateifreigaben" at the same moment. Nobody gains access by it, and the file can be shared again.

The confirmation covers the share, not the single access right (spec 056 R10). If the serving device changes the same
share while another own device ends the access, and its change wins, the card can say "Freigabe beendet" before the
serving device has received the end. The access ends there with its next sync. A confirmation per access right would
need its own synced record of the removal.
