# Implementation Plan: Large files from the chat go as a file share

**Branch**: `docs/125-plan` | **Date**: 2026-12-22 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/125-large-file-send/spec.md`

## Summary

A file above the chat limit is shared from the conversation with one confirmation: one command adds the contact's access
right to a file share of spec 056 and queues a message with a card. The card is a new optional field of the message, so
an older version shows a readable text. Using the card asks the contact's devices, as the file browser does, and then
uses its viewer and its transfers.

A copy from another device into a local folder survives a break because the reader waits and asks for the rest of the
same source version. Resuming uses a capability-gated, version-bound range read; sources without a reliable mark restart
from zero. For the closed vault a device-local table keeps where a copy stood and recovers a completed rename by its
persisted size and hash.

The decisions are in [research.md](research.md) (R1 to R10).

## Technical Context

**Language/Version**: Rust (the repository's toolchain); TypeScript and Vue 3 (Nuxt).

**Primary Dependencies**: what the repository has: Tauri 2, `tokio`, `iroh`, `serde`, haex-crdt, `ts-rs`, `haex-ui`.
**No new dependency.**

**Storage**: the vault database. Two new columns on `chat_attachments` (tracked) and one device-local table; see
[data-model.md](data-model.md).

**Testing**: targeted `cargo test`, `node --test scripts/check-*.ts`, two end-to-end scenarios.

**Target Platform**: Linux, Windows, macOS, Android. The only difference is how the file is picked on Android (R4).

**Project Type**: desktop and mobile app (Tauri 2 + Nuxt).

**Performance Goals**: a copy goes on within 30 seconds of both devices being online (SC-004); at most 8 MiB are read
again per break (SC-003).

**Constraints**: memory of a copy stays at one part, as today. A waiting copy holds one thread of the blocking pool, as
a paused one does today.

**Scale/Scope**: files of 20 GiB and more; at most 10 cards per message.

## Constitution Check

_Gate from `.specify/memory/constitution.md` and `.spaex/constitution.md`; checked before the research and again after
the design, with the same result._

| Principle                                | Status                                                                                                    |
| ---------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| No secrets in git, no local paths        | Pass. All paths in the documents are repository-relative.                                                 |
| Pinned revisions, opt-in sources         | Not touched.                                                                                              |
| Relay unavailability never blocks work   | Pass. A waiting copy blocks nothing else.                                                                 |
| Existing code first (graphify, ponytail) | Pass. See Reuse; no second way to transfer, no new dependency.                                            |
| Files under 500 lines                    | Pass with splits first: `remote.rs` (500) and `PeerConversation.vue` (541, with a documented split plan). |
| UI feedback                              | Pass. Errors are toasts; the notice, "waiting" and "ended" are standing states.                           |
| DESIGN.md building blocks                | Pass. See UI Building Blocks.                                                                             |
| Tests in files of their own              | Pass.                                                                                                     |

## Reuse

**Reused as it is**

- `Op::Stat` and the existing ranged read for ordinary copies: `src-tauri/src/files/peer/wire.rs`; add a
  version-bound ranged read for resume, with capability fallback to restart from zero
- `PeerStore` and `Connections`: `src-tauri/src/files/peer/store.rs`, `connect.rs`
- `share_at`, `create_share`, `save_grant`, `grant_for`: `src-tauri/src/files/share/store.rs`
- Actions `files.shares.revoke` and `files.shares.delete`: `src/stores/fileShareActionHandlers.ts`
- `useFilesTransfersStore().startAsync`: `src/stores/filesTransfers.ts`

**Extended**

- `MessageBody` gains `fileShares`: `src-tauri/src/chat/peer/envelope.rs`. Decode each entry separately from raw JSON
  so a malformed card does not reject the message. Touches `receive.rs`, `send.rs`.
- `insert_attachments` writes share rows: `src-tauri/src/chat/peer/receive.rs`. Callers: `receive.rs`, `send.rs`.
- `PeerMessage` gains `shares`: `src-tauri/src/chat/peer/messages.rs`. Caller: `chat_peer_messages_list`.
- The path, contact and serving checks of `src-tauri/src/files/share/manage.rs` are opened to the new additive function in
  `share/grant.rs`, which the chat uses. `save_from` keeps replacing a share's rights as its dialog shows them.
  `manage.rs` also handles revoke and delete-if-empty in one transaction.
- The listing of a shared single file reads the file, not its folder: `src-tauri/src/files/peer/serve/ops.rs`, `storage.rs`.
- `query` keeps per device whether it answered, refused or was not reached: `src-tauri/src/files/peer/contacts.rs`. Its
  caller `files_contact_query` keeps its answer.
- `Hooks` gains the optional waiting: `src-tauri/src/files/transfer/local.rs`. Built in `execution.rs`, `sync_copy.rs`,
  `agent/exec_write.rs` and test support; all but the first leave it empty.
- `Run::fetch` and `Run::download` into an ordinary local folder use the resuming reader; `download` and `fetch` move
  out of `src-tauri/src/files/transfer/remote.rs` first. Remote-storage and encrypted-folder writes keep today's
  behavior unless their destination write state can be recovered; they do not wait with an idle provider upload.
- `TransferEvent` and `TransferManager`: the waiting event, and closed told apart from cancelled:
  `src-tauri/src/files/transfer/mod.rs` (389 lines).
- The transfer store gains the states `waiting` and `interrupted`: `src/stores/filesTransfers.ts`

**New**

- `ResumingRead`, `src-tauri/src/files/transfer/remote_resume.rs`, plus the version-bound range operation in
  `src-tauri/src/files/peer/wire.rs`. Looked at `ExactBytes` (checks a length, knows no source to ask again),
  `Run::retried` (repeats a call, not a stream) and the ranged source of the media server (serves a player's requests,
  does not wait). None can hold a broken stream.
- The store of interrupted copies, `src-tauri/src/files/transfer/interrupted.rs`. Looked at `join_resume.rs` of the
  linking (resumes a link, not a file) and the tables of the sync rules (state of a rule, not of a copy).
- `chat_peer_share_files` and `chat_share_resolve`, `src-tauri/src/chat/peer/commands/shares.rs`. Resolve a single-file
  share with `Stat` at its known root; do not enumerate its parent. `chat_peer_send` uploads its files, which is what
  must not happen here.
- Registration of the two migrations, `src-tauri/src/identity/migrations_large_files.rs`.
- `usePeerAttachments`, `src/composables/usePeerAttachments.ts`: drawn out of `PeerConversation.vue` as its split plan
  says, then extended by the way to a file share.

## UI Building Blocks

**Reused as it is**

- `UiDrawerModal` for the confirmation and for picking a target folder: `haex-ui/components/ui/drawer/modal.vue`
- `UiButton`, `UiButtonIcon`: `haex-ui/components/ui/button/`
- `FilesFolderPicker` for "Kopieren nach…", and with `allowFiles` for picking on Android:
  `src/components/files/FolderPicker.vue`
- `FilesViewer` for "Öffnen": `src/components/files/Viewer.vue`
- `FilesAllAccess` for the missing access on Android: `src/components/files/AllFilesAccess.vue`
- `toast` for errors and for the answers "nicht erreichbar" and "nicht mehr freigegeben" to a tap

**Extended**

- `FilesTransferBar` (`src/components/files/TransferBar.vue`): the states `waiting` and `interrupted`, and an option to show
  only the transfers of its own tab.
- `ChatPeerMessageList` (`src/components/chat/PeerMessageList.vue`): shows cards, and leaves out the fallback text then.

**New**

- `ChatShareCard`, `src/components/chat/ShareCard.vue`. `ChatAttachmentBubble` was looked at: its states (loading from a
  server, gone, retry, saved) all describe a copy, and none fits a share, so extending it would join two components with
  one name. The type icon by media type is drawn out of it into `src/lib/files/mimeIcon.ts` and used by both. Line for
  `DESIGN.md`: "`ChatShareCard`: a file share in a conversation; sender: shared, ended; recipient: open, copy; the hint
  that the sender must be online is always visible there".
- `ChatShareLargeDialog`, `src/components/chat/ShareLargeDialog.vue`, on `UiDrawerModal`. `FilesShareDialog` edits name,
  contacts and levels of a share; here all three are given, and the notice is what matters. Line for `DESIGN.md`:
  "`ChatShareLargeDialog`: confirming that files above the chat limit are shared with the contact; names files, contact,
  level and that both vaults must be online".

**Feedback**: a finished share shows as the card, without a toast. "Wartet auf ‹Gerät›" is a standing state in the bar. A
failed transfer keeps its row with "Erneut versuchen" and shows its reason as a toast, as today.

## Project Structure

### Documentation (this feature)

```text
specs/125-large-file-send/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── chat-share-card.md
│   └── ipc.md
└── tasks.md
```

### Source Code (repository root)

```text
src-tauri/src/
├── chat/peer/                  # envelope, receive, send, messages; commands/shares.rs (new)
├── files/share/                # manage; grant.rs (new)
├── files/peer/contacts.rs
├── files/transfer/             # remote, mod, execution; remote_download.rs, remote_resume.rs, interrupted.rs (new)
└── identity/migrations_large_files.rs (new)
src/
├── components/chat/            # PeerConversation, PeerMessageList; ShareCard, ShareLargeDialog (new)
├── components/files/TransferBar.vue
├── composables/usePeerAttachments.ts (new)
├── lib/files/mimeIcon.ts (new)
└── stores/filesTransfers.ts
scripts/e2e/scenarios/          # chat-share-large-file, files-copy-resume (new)
```

**Structure Decision**: the feature extends the existing modules for chat, file shares and transfers. New files exist
where a file would pass 500 lines or where a piece has a responsibility of its own.

## Delivery

| PR  | Content                                                            | Stories |
| --- | ------------------------------------------------------------------ | ------- |
| A   | Rust: card in the message, sharing from the chat, resolving a card | 1, 2    |
| B   | Window: split of `PeerConversation`, dialog, card, open, copy, end | 1, 2    |
| C   | A copy waits and continues while the vault is open                 | 3       |
| D   | A copy can be continued after the vault was closed                 | 4       |

C needs neither A nor B and can be built beside them. D needs C. Each pull request goes against `main` after the one it
needs has landed, so none is stacked.
