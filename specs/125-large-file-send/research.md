# Research: Large files from the chat go as a file share

Findings from the code are at `main`, `cedaa05db`. "R" numbers are referenced from `plan.md`, `data-model.md` and the
contracts.

## R1. The share card is a field of its own beside the attachments

**Decision**: `MessageBody` (`chat/peer/envelope.rs`) gains `fileShares: FileShareRef[]`, left out when empty. The
message's `text` holds a readable sentence with the file's name and size and the hint that a newer HaexVault is needed.
A build that knows `fileShares` shows the cards and not this text.

**Why**: `Attachment` is a tagged enum without a fallback. A build of today that meets an unknown `kind` cannot decode
the envelope and drops the whole message, so a new attachment kind would break FR-011. Unknown fields of
`MessageBody` are ignored by serde, so an old build shows the text.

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
write. Granting is a new additive function in `files/share/manage.rs`, taken out of `save_from`, which calls it as well.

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
`files/peer/contacts.rs` and answers `ready` (storage id and path), `unreachable`, `notShared` or `noContact`. The query
notes per device whether it answered, refused or was not reached, instead of dropping the reason. The card names its
serving device, so an answer of another device of the same contact does not count as "not shared".

**Why**: the query already writes the received share, which transfers and viewer need. A device that serves this vault
nothing closes in the handshake, and `dial_error` maps that to `MissingRight`, not to `Network`. So "no longer shared"
and "not reachable" can be told apart, without the serving device saying more than today.

**Limit**: the refusal carries no reason (spec 056 FR-009), and a connection that breaks during the handshake looks the
same. The command therefore dials a refusing device a second time before it answers `notShared`.

**Path**: a file share lists exactly its file, whose name may differ from the share's name. The command lists the root
to get it.

## R6. A copy waits inside the reader

**Decision**: a new `ResumingRead` (`files/transfer/remote_resume.rs`) wraps a read from another device. It counts the
bytes it handed out. When the stream breaks, it waits, asks the file's head again, compares size and version mark with
those from the start, and requests the range from the count on. `remote.rs` uses it wherever it reads from a
`Protocol::Peer` source: to this device, to a storage and into an encrypted folder.

**Why**: the transfer does not end, so nothing about partial files, uploads in parts or the plan changes. The part file
beside the target stays because the function that would remove it has not returned. At most the bytes on the way are
read twice (FR-015). `Op::Read` has had a start since spec 056, so the protocol does not change.

**When it waits, when it stops**:

| Answer                                            | What happens                                    |
| ------------------------------------------------- | ----------------------------------------------- |
| `Network`, `TimedOut`                             | Waits and tries again                           |
| `MissingRight`                                    | Tries once more after the next wait, then fails |
| `NotFound`                                        | Fails                                           |
| Head differs, or the device gives no version mark | Fails with "the file has changed" (`Conflict`)  |

The second try for `MissingRight` is there because a connection that breaks during the handshake looks like a refusal.

**Waits**: 1, 2, 4, 8 and then every 15 seconds, checked for cancel every 50 ms. With at most 15 seconds between two
tries, SC-004 (30 seconds) leaves room for the dial.

**Only for transfers of the window**: file sync rules (`sync_copy.rs`) and agents (`agent/exec_write.rs`) run the same
code and must not wait for hours. Waiting is a field of `Hooks` that only the window's transfers set; without it the
behaviour is today's.

**Alternatives**: keep the part file and resume in `retry` (needs bookkeeping for each target and a person's tap);
longer `RETRIES` (cover the start of a call only, not a stream that breaks).

## R7. The version mark is enough

**Decision**: compare `size` and `etag` of `Op::Stat`. For a file of the serving device `etag` is size, modification
time in nanoseconds and inode (`local_fs::etag_of`); a storage gives its own.

**Why**: the same mark decides about write conflicts in spec 056 FR-036. The connection is authenticated and
encrypted, so no checksum of the content is needed.

**Limit**: a program that changes a file and puts size and modification time back is not noticed, as in spec 056.

## R8. Continuing after the vault was closed needs a stored checkpoint

**Decision**: a device-local table keeps, for a copy from another device into an ordinary folder of this device, the
source, the target, the list of files, how many are done, and for the current one its part file, version mark and
checkpoint. The checkpoint is written after `sync_data`, every 8 MiB. Continuing cuts the part file to the checkpoint
and starts `ResumingRead` there.

**Why a checkpoint and not the length of the part file**: after a power loss the file can be longer than what reached
the disk. 8 MiB between two checkpoints is what FR-015 allows.

**Why the stored list**: listing the folder again could give another order, and finished files would ask about taken
names.

**Closing the vault and cancelling look the same to a transfer today** (one child token). The manager tells them apart
by the gate's own token: closed means keep the part file and the row, cancelled means remove both.

**Limits**: copies into a storage or an encrypted folder are not listed after closing. Their partial data lies in an
upload at the provider, which today is dropped when the vault closes. Moves are left out too: spec 044 removes the
source file by file, and continuing one is a decision of its own.

## R9. Progress of a copy started in the chat

**Decision**: the conversation shows `FilesTransferBar` with a new option that limits it to the transfers of its own
tab. The state `waiting` joins `running`, `paused` and `failed`.

**Why**: name conflicts, cancel and failure already live in this bar. The transfers of all tabs share one store, so the
file browser shows the same copy.

## R10. Ending the access from the card

**Decision**: the window runs `files.shares.revoke` and, when the answer has no access right left,
`files.shares.delete`. The listing of messages joins the access right of the conversation's vault, so the card knows
whether it still exists, also after a change in "Meine Dateifreigaben". The conversation reloads on changes of
`haex_file_share_grants`.

**Why**: both actions exist. No new command is needed.
