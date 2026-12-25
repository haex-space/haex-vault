---
description: 'Task list for sharing large files from the chat'
---

# Tasks: Large files from the chat go as a file share

**Input**: [spec.md](spec.md), [plan.md](plan.md) (with its `## Reuse` and `## UI Building Blocks`),
[research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: included, in files of their own. The success criteria are test-shaped, and a failing test names what it saw.

**Organization**: by user story. The letters A to D are the pull requests in `plan.md`, "Delivery".

## Format: `- [ ] T### [P?] [US#?] Description with file path`

- **[P]**: different files, no dependency on an unfinished task.
- `rs/` stands for `src-tauri/src/`. All other paths are relative to the repository root.
- Everything runs in the Nix dev shell, cargo through `pnpm worktrees cargo`, targeted tests only.
- A new name that is not in the plan's Reuse section needs a graphify query first.

---

## Phase 1: Setup

No setup: the feature adds no dependency and no project structure.

---

## Phase 2: Foundational (PR A)

**Purpose**: the card in the message and in the database. Stories 1 and 2 need it. Story 3 does not.

- [x] T001 Register the migration `chat_attachment_share` from a new file `rs/identity/migrations_large_files.rs`, called by `rs/identity/migrations.rs` as `brain::migration::register` is: columns `share_id TEXT` and `share_device TEXT` on `chat_attachments`. Raise `HAEX_TRIGGER_VERSION` by one. Test that a vault gets both columns (haex-crdt 0.6 opens no vault of a truncated migration set, so the upgrade itself has no unit test) and that a card row reaches an own device.
- [x] T002 Add `FileShareRef { share, device, name, mime, size }` and `MessageBody.file_shares` (`fileShares`, default empty, left out when empty) to `rs/chat/peer/envelope.rs`, as in `contracts/chat-share-card.md`. Decode the field as raw JSON values and validate each reference independently so a malformed or wrongly typed entry is skipped without rejecting the message or losing its text. In `rs/chat/peer/envelope_tests.rs`: round trip; a body without the field decodes; a copy of today's body type decodes a body with the field and keeps its text; invalid entries are skipped; "at most 10, counted together with `attachments`".
- [x] T003 Write and read card rows (needs T001, T002). `insert_attachments` in `rs/chat/peer/receive.rs` stores each valid reference as `kind = 'share'`, ids counting on after the files, and skips an invalid reference without dropping the message or valid references. `rs/chat/peer/messages.rs` lists them as `shares` with `active` from the conversation vault's row in `haex_file_share_grants`, and keeps them out of `attachments`. Tests in `rs/chat/peer/receive_tests.rs`, `envelope_tests.rs` and `rs/chat/peer/commands/shares_tests.rs`: mixed valid and invalid refs keep text and valid cards; no vault id is taken from the message; no download is queued for a card.
- [x] T004 [P] Draw the additive grant out of `save_from` (`rs/files/share/manage.rs`) into `rs/files/share/grant.rs`. `save_from` sets a share's name and rights as its dialog shows them, so it keeps its own loop; both use the same path, contact and serving checks. It creates the share when the path has none, adds the right, and never lowers a level or touches another contact's right. Tests in `rs/files/share/grant_tests.rs`: new share, existing share, a higher level stays, another contact's right stays, a path in HaexVault's own data is refused.

**Checkpoint**: a message with a card is stored, listed and synced; file shares behave as before.

---

## Phase 3: User Story 1 - Share a large file from the chat (P1, PRs A and B)

**Goal**: one confirmation shares the file and sends the card; the recipient opens or copies it from the card.

**Independent test**: quickstart, steps 1 to 3 and 8.

### PR A: Rust

- [x] T005 [US1] `chat_peer_share_files` in a new `rs/chat/peer/commands/shares.rs`, as in `contracts/ipc.md`: resolve all paths, then in one transaction grant (T004) and queue one message (T003) with the fallback text. Answer an idempotency key that was already used with the first message. Tests in `rs/chat/peer/commands/shares_tests.rs`: a failure while queueing leaves no access right; every refusal of the contract writes nothing; a repeated key sends once.
- [x] T006 [P] [US1] Let `query` in `rs/files/peer/contacts.rs` keep per device whether it answered, refused or was not reached. The answer of `files_contact_query` stays as it is. Test the three outcomes beside the existing tests of the module.
- [x] T007 [US1] `chat_share_resolve` in `rs/chat/peer/commands/shares.rs` (needs T006), as in `contracts/ipc.md`: the contact comes from the message's sender vault, the outcome from the card's `share_device`, and the path from listing the share's root, which the serving device answers for a single file without reading the folder around it (`rs/files/peer/serve/ops.rs`, `storage.rs`). A refusing device is dialled a second time before `notShared`. Tests: `ready`, `unreachable`, `notShared` (refused twice, and answered without the share), `noContact`; another device's answer does not make it `notShared`; resolving still works when the share's parent contains more entries than a listing can return.
- [x] T008 [US1] Register both commands, generate the TypeScript types, add the action `chat.peer.shareFiles` to `src/lib/actions/chatActions.ts` and its handler to `src/composables/useChatTab.ts`, closed to agents. Test that in `scripts/check-chat-share-action.ts`, part of `check:agent-actions`.

### PR B: window

- [x] T009 [US1] Split `src/components/chat/PeerConversation.vue` (541 lines) without a change in behaviour, as its split plan says: `src/components/chat/PeerConversationHeader.vue`, `src/components/chat/PeerConversationConfirm.vue`, `src/composables/usePeerAttachments.ts`. A commit of its own.
- [x] T010 [P] [US1] Draw the icon by media type out of `src/components/chat/AttachmentBubble.vue` into `src/lib/files/mimeIcon.ts`.
- [x] T011 [P] [US1] `src/components/chat/ShareLargeDialog.vue` on `UiDrawerModal`, with its line in `DESIGN.md`: names files, contact, the level "Lesen", and that the transfer is direct and both vaults must be online (FR-002). Texts in `src/i18n/locales/de.json` and `en.json`.
- [x] T012 [US1] `src/components/chat/ShareCard.vue` with its line in `DESIGN.md` (needs T010): name, size, the standing hint that the sender must be online, "Öffnen", "Kopieren nach…". It asks nothing until it is used (FR-008).
- [x] T013 [US1] Lead a file above the chat limit from `usePeerAttachments` into the dialog in a direct conversation (needs T009, T011). Groups and notes keep today's message. Files below the limit stay in the composer. A failure is a toast and leaves the message field as it was.
- [x] T014 [US1] Android (needs T013): for a `content://` address the dialog explains why the file is picked again and opens `FilesFolderPicker` with `allowFiles`, or `FilesAllAccess` when the access is missing. Test the choice as a pure function in `scripts/check-chat-share-large.ts` and add the file to the `check:chat-state` group in `package.json`.
- [x] T015 [US1] Show the cards in `src/components/chat/PeerMessageList.vue` without the fallback text (needs T012). "Öffnen" resolves and opens `FilesViewer`; "Kopieren nach…" resolves, picks a folder and calls `startAsync('copy', …)`. The other three answers are toasts with a text each (FR-009).
- [x] T016 [US1] Give `src/components/files/TransferBar.vue` an option for the transfers of its own tab and show it in the conversation.
- [x] T017 [US1] `scripts/e2e/scenarios/chat-share-large-file.test.ts`, on the pattern of `file-shares.test.ts`: share a sparse file above the limit, card on both sides, copy, compare checksums, stop the sender and see "not reachable".

**Checkpoint**: large files can be handed over from the chat. This is the MVP.

---

## Phase 4: User Story 2 - End the access from the conversation (P2, PR B)

**Goal**: "Freigabe beenden" on the sender's card ends this contact's access.

**Independent test**: quickstart, step 6.

- [x] T018 [US2] Sender's side of `src/components/chat/ShareCard.vue`: "Freigabe beenden" with a confirmation in `PeerConversationConfirm.vue`, then atomically revoke this contact's right and delete the share only if no rights remain in the same transaction. The card shows "beendet" as a standing state from `active`. Test concurrent grant and revoke/delete so a newly added right cannot be deleted with the share.
- [x] T019 [US2] Reload the conversation on changes of `haex_file_share_grants` through `onVaultTablesChanged`, so a change in "Meine Dateifreigaben" shows on the card. Extend `scripts/check-chat-live-data.ts`.
- [x] T020 [US2] Extend `scripts/e2e/scenarios/chat-share-large-file.test.ts`: end the access, the recipient's card says that the file is no longer shared, and another contact's right on the same file stays.

---

## Phase 5: User Story 3 - A copy continues after a break (P2, PR C)

**Goal**: a copy from another device waits and goes on by itself.

**Independent test**: quickstart, steps 4 and 5. Needs nothing from phases 2 to 4.

- [x] T021 [US3] Move `download` and `fetch` out of `rs/files/transfer/remote.rs` (500 lines) into `rs/files/transfer/remote_download.rs`, without a change in behaviour. A commit of its own.
- [x] T022 [US3] `ResumingRead` in a new `rs/files/transfer/remote_resume.rs` with the table and waits of research R6 and the comparison of R7. Resume only into an ordinary local folder, using a strong source version mark and a range read bound to that version. Tests in `rs/files/transfer/remote_resume_tests.rs` with a source that breaks at given positions and a clock that does not sleep: three breaks give the right bytes; each row of the table; a changed file; weak or missing version mark; unsupported version-bound read restarts from zero; cancel while waiting; bytes read again per break stay at or below 8 MiB (FR-015).
- [x] T023 [US3] Add the optional waiting to `Hooks` in `rs/files/transfer/local.rs` and leave it empty in `rs/files/transfer/sync_copy.rs`, `rs/files/agent/exec_write.rs` and `rs/files/encrypted/test_support.rs`. Test that a sync copy still fails at once.
- [x] T024 [US3] Apply `ResumingRead` only to supported copies into ordinary local folders (needs T021 to T023). For storage-provider and encrypted destinations, preserve current transfer behavior unless the destination write session can be recovered; never leave an idle provider upload session while waiting for the source. Tests in `rs/files/transfer/remote_tests.rs`: version-bound range reads, restart fallback for weak marks and peers without the capability, and after changed file, lost access or cancel nothing is left under the final name or as an unsafe part file (FR-014); an own device and a received share behave the same (FR-017).
- [x] T025 [US3] Send `TransferEvent::Waiting` from `rs/files/transfer/mod.rs` and set the hook in `rs/files/transfer/execution.rs`. Add the state `waiting` to `src/stores/filesTransfers.ts` and "Wartet auf ‹Gerät›" with cancel to `src/components/files/TransferBar.vue`. Give a changed file its own error text. Extend `scripts/check-files-state.ts`.
- [x] T026 [US3] `scripts/e2e/scenarios/files-copy-resume.test.ts`: stop the serving vault in the middle of a copy, see the waiting state, start it again, the copy ends with the right checksum within 30 seconds of the device being back plus the remaining transfer.

---

## Phase 6: User Story 4 - Continue after the own vault was closed (P3, PR D)

**Goal**: an interrupted copy is listed after the next opening and goes on where it stopped.

**Independent test**: quickstart, step 7. Needs phase 5.

- [x] T027 [US4] Register the migration `files_interrupted` in `rs/identity/migrations_large_files.rs`: table `haex_files_interrupted_no_sync` with the columns of `data-model.md`. Test that no change of it reaches the sync.
- [x] T028 [US4] The store in a new `rs/files/transfer/interrupted.rs`: write before the first byte, a checkpoint after `sync_data` every 8 MiB, finalizing path/size/SHA-256 before the final rename, and remove. Recover a crash after rename by matching the recorded path, size, and hash; treat a mismatch as a real destination conflict and never overwrite it. Removing rows "older than 30 days" with their part file runs when the vault opens. Tests in `rs/files/transfer/interrupted_tests.rs`, among them crashes before and after rename, unrelated destination with same name, and only a part file with HaexVault's own name pattern is ever deleted.
- [x] T029 [US4] Tell a closed vault from a cancelled copy in `rs/files/transfer/mod.rs` by the gate's own token, and keep the part file and the row in the first case. Only for copies from another device into an ordinary folder (research R8).
- [x] T030 [US4] `files_interrupted_list`, `files_interrupted_continue`, `files_interrupted_discard` as in `contracts/ipc.md` (needs T028, T029), in a new `rs/files/transfer/interrupted_commands.rs`. Continuing checks free space, cuts the part file to the checkpoint, and requires a strong version mark plus version-bound range read; unsupported peers or weak marks discard the partial and restart from zero. Tests: continue in the middle of a folder; part file shorter than the checkpoint or gone starts that file again; changed source fails and cleans up.
- [x] T031 [US4] The list `interrupted` in `src/stores/filesTransfers.ts` and `src/components/files/InterruptedCopies.vue` with "Fortsetzen" and "Verwerfen", read after the vault was opened. Tests in `scripts/check-files-interrupted.ts`.
- [x] T032 [US4] Extend `scripts/e2e/scenarios/files-copy-resume.test.ts`: close the copying vault in the middle, open it, continue, compare checksums.

---

## Phase 7: Polish

- [ ] T033 [P] Describe share cards and continuing copies in the in-app help texts beside those of spec 056, and add the field `fileShares` to `specs/072-unified-chat/contracts/nostr-chat.md`.
- [ ] T034 Run both end-to-end scenarios through `workflow_dispatch` on desktop and Android before each merge that touches them.
- [ ] T035 Go through `quickstart.md` by hand with two devices, one of them a phone, including a file of at least 20 GiB with three breaks (SC-003). Then set the spec's status to Done.

---

## Dependencies

```text
Phase 2 (T001–T004) ─▶ US1 (T005–T017) ─▶ US2 (T018–T020)
US3 (T021–T026) ─▶ US4 (T027–T032)
both ─▶ Polish
```

- PR A: T001–T008. PR B: T009–T020, after A. PR C: T021–T026, at any time. PR D: T027–T032, after C.
- T001 and T027 share a file, and B, C and D share `TransferBar.vue`: the later one rebases.

## Parallel work

- Phase 2: T004 beside T001–T003.
- US1: T006 beside T005; T010 and T011 beside T009.
- US2: none, the tasks share the card.
- US3 beside the whole of US1 and US2, in a worktree of its own.
- US4: none, each task needs the one before.

## Implementation strategy

A and B first: with them, large files can be handed over, and a break costs a restart, as for any copy between devices
today. C removes that restart, D covers the closed vault. Each pull request can be released by itself.
