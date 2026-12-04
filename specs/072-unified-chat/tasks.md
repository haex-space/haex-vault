---
description: 'Task list for spec 072-unified-chat'
---

# Tasks: One chat for the agent and for contacts, delivered over Nostr

**Input**: Design documents from `/specs/072-unified-chat/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/nostr-chat.md](./contracts/nostr-chat.md),
[contracts/blossom.md](./contracts/blossom.md), [contracts/ipc.md](./contracts/ipc.md),
[quickstart.md](./quickstart.md), [ADR 0024](../../docs/adr/0024-chat-over-nostr-and-blossom.md)

**Tests**: Included. The constitution requires a runnable check for non-trivial logic, and SC-005 (no
plaintext on Nostr-Relays or Blossom-Servers), SC-006 (no duplicate, none lost), SC-010 (agent gate) and
FR-056 (group convergence) need dedicated catalogs. Rust tests live in `*_tests.rs` next to the file
(`#[cfg(test)] #[path = "…_tests.rs"] mod tests;`), never inline. No public network in `cargo test`:
Nostr through `MockRelay` (nostr-sdk `local-relay`), Blossom through the in-process server of T056,
clocks injected. Build only the affected targets with `-j 4`; ask the operator before a full workspace
build.

**Commands**: Rust checks run as `nix develop --command scripts/with-nix-host-bridge.sh cargo …
--manifest-path src-tauri/Cargo.toml -j 4`; frontend and formatting as `nix develop --command pnpm …`.

**Graphify**: Before naming any new function, type, module, component or command, run a bounded
`graphify query "<question>" --budget 1200` (refresh with `graphify update .` when
`graphify-out/.meta.json` does not match the fork point) and prefer extending a match; record the
candidates checked in the PR description. research.md R21 lists the starting set.

**Transport rule** (operator 2026-11-01, FR-018): messages and files travel only through Nostr-Relays and
Blossom-Servers. No task adds an iroh protocol or any direct device-to-device path for the chat.

**Organization**: phases follow the delivery slices of plan.md; each slice is one PR, reviewed and merged
before the next starts on top of `main`. Within a slice, tasks carry the label of the story they serve.

| PR  | Phases                                 | Tasks     | Content                                                        |
| --- | -------------------------------------- | --------- | -------------------------------------------------------------- |
| A   | –                                      | –         | docs (#724)                                                    |
| B   | Phase 1, Phase 2, Phase 3 (US1)        | T001–T022 | migration, store, conversation list, ChatApp split             |
| C   | Phase 4 (US2)                          | T023–T047 | wrapping, delivery service, outbox, receipts, notifications    |
| D   | Phase 5 (US5)                          | T048–T055 | requests and blocking                                          |
| E   | Phase 6 (US3, US8 Blossom part)        | T056–T073 | HXCF, Blossom client, transfers, chat file store, sweep        |
| F   | Phase 7 (US4)                          | T074–T084 | groups                                                         |
| G   | Phase 8 (US6)                          | T085–T089 | contact share in the chat                                      |
| H   | Phase 9 (US7)                          | T090–T097 | agent grant, actions, confirmation, MCP                        |
| I   | Phase 10 (US8 rest), Phase 11 (polish) | T098–T111 | settings, upload key, presets test, e2e, platforms, manual run |
| Q   | Phase US9 (added 2026-11-28)           | T155–T169 | message queue, injection into the running turn, chips          |

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: User story from spec.md (US1–US8)

---

## Phase 1: Setup (PR B)

**Purpose**: module skeleton and shared test rigs.

- [x] T001 Create module `chat::peer` (`src-tauri/src/chat/peer/mod.rs`) and add `pub mod peer;` to `src-tauri/src/chat/mod.rs`; each later slice adds its submodules when it adds their first user (no empty files, no dead code under `-D warnings`)
- [x] T002 [P] Create `src-tauri/src/chat/peer/ids.rs` with a fixed `CHAT_NS: Uuid` and derived ids per data-model.md: direct thread `UUIDv5(CHAT_NS, "direct" ‖ sorted(own vault, peer vault))`, member `UUIDv5(thread_id ‖ vault)`, message `UUIDv5(thread_id ‖ sender_vault ‖ event id)`, attachment `UUIDv5(message id ‖ index)`, delivery `UUIDv5(message id ‖ recipient vault)`; tests in `ids_tests.rs` (stable values, order-independence of the direct id)
- [x] T003 [P] Create `src-tauri/src/chat/peer/test_support.rs`: vaults in one process with exchanged cards (`ChatDevice::genesis`, `learn`, `learn_card`), a second own device (`link`), an in-process Nostr-Relay (`mock_relay`: nostr-sdk `LocalRelay` without the 60-events-a-minute limit of `MockRelay`), devices that close and open again (`stop`, `start`); the outbox and receive functions take `now` as an argument instead of an injected clock; modelled on `src-tauri/src/extensions/peers/test_support.rs` — built in PR C1 together with its first user (T027), not in PR B

---

## Phase 2: Foundational (PR B)

**Purpose**: schema and storage every story needs. ⚠️ No story work before this phase is done.

- [x] T004 Create `src-tauri/src/identity/migrations_chat_contacts.rs` with `NAME_0049 = "0049_chat_contacts"`: `ALTER TABLE chat_threads ADD COLUMN` `kind TEXT NOT NULL DEFAULT 'agent'`, `state TEXT NOT NULL DEFAULT 'active'`, `peer_vault TEXT NULL`, `muted INTEGER NOT NULL DEFAULT 0`, `last_read_at INTEGER NULL`, `picture BLOB NULL`, `meta_at INTEGER NULL`, `meta_op TEXT NULL`; new CRDT tables `chat_members`, `chat_peer_messages` (index `(thread_id, sort_at, id)`), `chat_attachments`, `chat_deliveries` and `_no_sync` tables `chat_outbox_no_sync`, `chat_wraps_seen_no_sync`, `chat_relay_cursors_no_sync`, `chat_blobs_no_sync`, `chat_attachment_files_no_sync`, `chat_group_parts_no_sync` exactly as in data-model.md; no UNIQUE constraint on any synced table; statements separated by `\n--> statement-breakpoint\n`; `#[cfg(test)] SYNCED_TABLES`
- [x] T005 Register 0049 in `haex_migration_source()` and bump `HAEX_TRIGGER_VERSION` 30 → 31 with a changelog line in `src-tauri/src/identity/migrations.rs`; declare the module and its test module in `src-tauri/src/identity/mod.rs`
- [x] T006 [P] Tests in `src-tauri/src/identity/migrations_chat_contacts_tests.rs`: fresh vault and upgrade from 0048 (`migration_source_before`), every new table exists, synced tables have the CRDT columns and `_no_sync` ones do not, no unique index on synced tables, existing `chat_threads` rows read `kind = 'agent'`, `state = 'active'` and their `chat_messages` are unchanged (SC-001, quickstart A1)
- [x] T007 Implement `src-tauri/src/chat/peer/store.rs` for PR B: `ConversationKind` (`agent`, `direct`, `group`), `ConversationState` (`active`, `request`, `closed`), the list over all kinds with unread count (`sort_at > last_read_at`, others' messages only), last message preview and newest activity, `open_direct` (derived id, two member rows, refuses the own vault), `set_muted`, `delete` (agent rows through `storage::chat_threads`, peer rows with members, messages, attachments, deliveries); check-then-write, no `INSERT … ON CONFLICT`; tests in `store_tests.rs`. Message and delivery accessors come with their first users in PR C; attachment accessors in PR E; `chat_peer_messages.idempotency_key` is reserved in this migration for sender retries.
- [x] T008 [P] ts-rs types `ChatConversation`, `ChatConversationKind`, `ChatConversationState` in `src-tauri/src/chat/peer/store.rs` (camelCase, exported to `src/types/bindings/`); `ChatPeerMessage`, `ChatAttachment`, `ChatDeliveryState`, `ChatMember` come with their commands in PR C/E/F

**Checkpoint**: schema and store ready.

---

## Phase 3: User Story 1 - One chat app for the agent and for contacts (Priority: P1) 🎯 MVP (PR B)

**Goal**: agent, direct and group conversations in one list; agent chats unchanged; a direct conversation
can be opened from the address book.

**Independent Test**: update a vault with agent conversations, open the chat, see them unchanged, start a
direct conversation from the address book and see it in the same list (spec US1).

### Tests for User Story 1

- [x] T009 [P] [US1] Tests in `src-tauri/src/chat/peer/store_tests.rs` for the list (agent rows included, filter by kind, `requests` separate, newest activity first, unread counts from `last_read_at`, preview) and `open_direct` (creates once, the same id on both sides, refuses the own vault), mute, delete of both kinds, and that the agent storage never sees a contact conversation
- [x] T010 [P] [US1] Extend `scripts/check-chat-navigation.ts` (`pnpm check:chat-state`) for the location `contact/:id`: opens on top of the agent conversation without aligning it away, back/forward, initial location on mount, `/` leaves it; harness `scripts/lib/chat-state-harness.ts` provides `useAgentModelState` and an empty `useConversations`

### Implementation for User Story 1

- [x] T011 [US1] Commands `chat_conversations_list`, `chat_conversation_open_direct`, `chat_conversation_mute`, `chat_conversation_delete` (agent rows via `storage::chat_threads::delete_thread_and_messages`, peer rows with members, messages, attachments, deliveries) in `src-tauri/src/chat/peer/commands/conversations.rs` (module `chat::peer::commands` split by area to stay below 500 lines: `conversations`, `messages`, `requests`, `files`, `groups`, `settings`), registered in `src-tauri/src/lib.rs` (contracts/ipc.md)
- [x] T012 [US1] Limit every reader and change of `src-tauri/src/storage/chat_threads.rs` to `kind = 'agent'` (new rows get the column default), so the agent's commands (`list_threads`, `rename_thread`, `delete_thread`, `send_message`) never see or change a contact conversation; covered by T009
- [x] T013 [P] [US1] Composable `src/composables/useConversations.ts`: contact and group conversations with display name (contact, else card name) and photo from the address book, live refresh via `onVaultTablesChanged(['chat_threads','chat_peer_messages','chat_members','chat_deliveries','haex_contacts*'])`, command wrappers
- [x] T014 [US1] Keep the agent conversation in `src/components/apps/ChatApp.vue` (its state is shared with the tab actions) and move the model wiring (model store, `sendDisabled`, `composerInputDisabled`, `isDelegateModel`, error banner, `showModelSelection`, model actions) into `src/composables/useAgentModelState.ts` without behaviour change; ChatApp renders `ChatPeerConversation` when `activePeerId` is set, else the agent section
- [x] T015 [US1] Turn `src/components/chat/ThreadSidebar.vue` into the conversation list: agent and peer rows in one list by newest activity, filters "Alle", "Agent", "Kontakte", "Gruppen", "Mit Kontakt schreiben"; peer rows in `src/components/chat/PeerListItem.vue` with `ContactsAvatar`, name, preview, time, `ShadcnBadge` unread, muted mark (literal `lucide:*` names) (FR-001, FR-002); the "Anfragen" entry comes with PR D
- [x] T016 [US1] Location `contact/:id` in `src/components/wm/appRoutes.ts` and `src/composables/useChatNavigation.ts` (`contactChatPath`, `activePeerId`, tab title of the contact conversation); `requests` comes with PR D
- [x] T017 [P] [US1] New `src/components/chat/PeerConversation.vue` (header with name and avatar, empty message area, composer without model/effort/permission/agent controls but with text, attachment button and dictation via `ChatVoiceInputControl`; FR-006) — sending is wired in US2
- [x] T018 [P] [US1] New `src/components/chat/NewContactDialog.vue` ("Mit Kontakt schreiben"): search, only contacts with a confirmed card of another vault, never "Ich" (FR-004); groups (several contacts plus a name) join it in PR F
- [x] T019 [US1] "Nachricht senden" in `src/components/contacts/EntryPage.vue` next to "Teilen" when `contact.card` exists and not `isSelf`; otherwise the hint that the contact first needs to share its vault address (US1 scenarios 4, 6)
- [x] T020 [P] [US1] Actions `chat.contact.open`, `chat.contact.openDirect`, `chat.conversation.mute` (not agent-callable) in `src/lib/actions/chatActions.ts`; handlers in `src/composables/useChatTab.ts`; `chat.conversation.delete` deletes a contact conversation only for the user (an agent gets "no conversation", FR-072)
- [x] T021 [P] [US1] i18n `actions.chat.contact.*`, `actions.chat.conversation.mute`, `chat.list.*`, `chat.peer.*`, `chat.newContact.*`, `contacts.message.*` in `src/i18n/locales/de.json` and `en.json`
- [x] T022 [US1] Keep `ChatApp.vue`, `ThreadSidebar.vue` and `useChatTab.ts` below 500 lines; run `pnpm check:chat-state`, `pnpm lint`, `pnpm typecheck`, `cargo test --lib chat::`, `cargo test --lib migrations_chat_contacts`, clippy for both feature sets

**Checkpoint**: PR B — one list, agent chats unchanged, empty direct conversations from the address book.

---

## Phase 3b: User Story 1 revision - The list as a messenger (Priority: P1) (PR B2)

**Goal**: the list looks like a common messenger (clarification 2026-11-01): one entry per contact and
group plus exactly one "Agent" and one "Ich" entry; agent sessions live behind "Neue Sitzung" and
"Verlauf" in the agent's conversation view; "Ich" holds notes to oneself (FR-001, FR-002, FR-002a,
FR-002b, FR-004).

**Independent Test**: open the chat with several agent sessions and a contact conversation: the list
shows "Agent", "Ich" and the contact once each; "Agent" opens the latest session, "Verlauf" lists every
session, "Neue Sitzung" opens an empty one; a note written under "Ich" shows without delivery state and
queues nothing for Nostr.

- [x] T112 [P] [US1] New `src/components/chat/AgentListItem.vue`: the "Agent" entry with the agent icon, name `chat.agent.name`, the title of the latest session as preview and its time, styled like `PeerListItem.vue` (FR-001)
- [x] T113 [US1] `src/components/chat/ThreadSidebar.vue` becomes the messenger list: drop the kind filters and the per-session rows, render the "Agent" entry (always, sorted by its latest session's `updatedAt`) among the peer rows by newest activity, one button "Neue Unterhaltung" that opens `NewContactDialog` (FR-001, FR-002, FR-004); the "Anfragen" entry still comes with PR D
- [x] T114 [US1] New `src/components/chat/AgentSessionsPopover.vue` ("Verlauf"): every agent session with title and time, newest first, open, rename and delete with the confirmation dialog, moved from `ThreadSidebar.vue` (FR-002a)
- [x] T115 [US1] New `src/components/chat/AgentHeader.vue` above the agent conversation in `src/components/apps/ChatApp.vue`: name, the open session's title, "Neue Sitzung" (`data-testid="chat-new"`) and "Verlauf" (`data-testid="chat-history"`); a click on the "Agent" entry opens the latest session, or a new one when there is none (FR-001, FR-002a)
- [x] T116 [P] [US1] i18n `chat.agent.*`, `chat.list.newConversation`; drop `chat.list.filter.*` in `src/i18n/locales/de.json` and `en.json`
- [x] T117 [P] [US1] E2E helpers in `scripts/e2e/lib/sync-ui.ts`: `chatTitles` reads the sessions from "Verlauf" (opens it when closed); update the hooks table in `specs/016-e2e-testing/contracts/test-hooks.md`
- [x] T119 [P] [US1] Tests in `src-tauri/src/chat/peer/notes_tests.rs` for notes: `open_note` creates once with the id derived from the own vault and only the own vault as member, the list shows it with kind `note` and no unread count, a note is stored without `chat_deliveries` or outbox rows, a retry with the same key answers the first note, delete removes it (FR-002b)
- [x] T120 [US1] `ConversationKind::Note` in `src-tauri/src/chat/peer/store.rs`, `ids::note_thread_id` in `ids.rs`, `store::open_note`; `send::message` stores a note without envelope, delivery or outbox rows (FR-002b)
- [x] T121 [US1] Command `chat_conversation_open_note` in `src-tauri/src/chat/peer/commands/conversations.rs`, registered in `src-tauri/src/lib.rs`; regenerate the `ChatConversationKind` binding
- [x] T122 [US1] "Ich" entry in the list (`src/components/chat/ThreadSidebar.vue`, name and photo of the own contact, `data-testid="chat-notes"`), opened through a tab action `chat.notes.open` in `src/composables/useChatTab.ts` and `src/lib/wm/chatActions.ts`; `PeerConversation.vue` shows notes without mute and relay hint (FR-002b)
- [x] T118 [US1] Checks: `pnpm lint`, `pnpm typecheck`, `pnpm check:chat-state`, `pnpm check:wm-navigation`, `pnpm format:check`

**Checkpoint**: the list reads like a messenger; agent sessions are reached only through the agent.

---

## Phase 4: User Story 2 - Write with a contact, online or not (Priority: P1) (PR C1 + C2)

**Goal**: text messages to a contact over stored Nostr gift wraps, with delivery states, own-device
completeness and notifications.

**Independent Test**: two vaults that are contacts; close B, send from A, open B, see the message on B
and _delivered_ on A; answer from B (spec US2, quickstart A3, A4).

**Split**: PR C1 is the Rust transport (T003, T023–T040, T046); PR C2 the notifications and the window
(T041–T045, T047).

### Tests for User Story 2

- [x] T023 [P] [US2] Tests in `src-tauri/src/sync/presence_tests.rs` that presence keeps kind 21059, real `created_at` and the 16 KiB limit after T030
- [x] T024 [P] [US2] Tests in `src-tauri/src/chat/peer/wrap_tests.rs`: kind 1059, `p` tag, `expiration` = 30 days, `created_at` within 48 h back, wrap ≤ 60 KiB, rumor content > 24 KiB and text > 4,000 characters refused, a 24 KiB rumor fits, unknown envelope `type` not decoded
- [x] T025 [P] [US2] Tests in `src-tauri/src/chat/peer/verify_tests.rs` for every check of contracts/nostr-chat.md "Receiver checks": seen wrap, bad card signature, older card refused, seal key not on card or removed, `from` ≠ card vault, blocked vault (dropped, no receipt), `to` not the own vault, unknown `v` (quickstart A2)
- [x] T026 [P] [US2] Tests in `src-tauri/src/chat/peer/outbox_tests.rs`: back-off 5 s, 15 s, 1 min, 5 min, then 15 min; _failed_ after 24 h; resend re-queues; survives restart
- [x] T027 [P] [US2] Test `src-tauri/src/chat/peer/two_vaults_tests.rs` (in the crate, beside its test support, instead of a separate `tests/` binary): US2 scenarios 1–5, 7, 8, 9 with `MockRelay` (receiver closed, both open, sender offline, multi-device recipient seen once, no Nostr-Relay → failed with reason, card without Nostr-Relays → own relays + hint, newer card reaches new device)
- [x] T028 [P] [US2] Test `src-tauri/src/chat/peer/own_devices_tests.rs`: Anna's two devices never online together end with the same rows (FR-016, quickstart A4)
- [x] T029 [P] [US2] Soak test `src-tauri/src/chat/peer/soak_tests.rs` (`#[ignore]`): 1,000 messages between two vaults with two devices each, random on/offline, no duplicate, none lost (SC-006, quickstart A5)

### Implementation for User Story 2

- [x] T030 [US2] Generalise `wrap_payload` / `unwrap_rumor` in `src-tauri/src/sync/presence.rs`: wrap kind, `created_at` tweak and size limit as parameters; presence passes 21059, no tweak, 16 KiB (one wrapping implementation, research R1); the layers moved to `src-tauri/src/sync/gift_wrap.rs` (`WrapShape`, `wrap_shaped`, `unwrap_shaped`) so `presence.rs` stays below 500 lines
- [x] T031 [US2] `src-tauri/src/chat/peer/envelope.rs`: serde types of the envelope (`v`, `id`, `type`, `at`, `from`, `card`, `to`, `body`) and receipt (kind 24121) of contracts/nostr-chat.md; `text` ≤ 4,000 characters, ≤ 10 attachments, rumor content ≤ 24 KiB and a trial wrap ≤ 60 KiB checked before sending (`chat.error.tooLarge`)
- [x] T032 [US2] `src-tauri/src/chat/peer/wrap.rs`: wrap a rumor (kinds 24120/24121) to one device key with kind 1059, `["p", key]`, `["expiration", now + 30 days]`, `created_at` = now − random(0 … 48 h); unwrap with the device secret (`DeviceKeys`)
- [x] T033 [US2] `src-tauri/src/chat/peer/verify.rs`: the receiver checks of contracts/nostr-chat.md using `contacts::card` decode/verify, `contacts::card::received::{stored, replace, is_blocked}` and the `(list_generation, issued_at)` rule; a newer card of an existing contact replaces the stored one (FR-020); drops are logged with a reason code and without content
- [x] T034 [US2] `src-tauri/src/chat/peer/outbox.rs`: `chat_outbox_no_sync` (rumor, pending recipient vaults, attempts, `next_at`, `last_error`, `created_at`), back-off of research R6, _failed_ after 24 h with `failed_reason` (`noRelay`, `noDevices`, `tooLarge`); a row whose message has a failed delivery stays parked for "Erneut senden"
- [x] T035 [US2] `src-tauri/src/chat/peer/delivery.rs`: own `nostr_sdk::Client` per vault session; read relays = the Nostr-Relays on the own card and stored contacts' cards (`targets::listening_relays`); subscribe `{"kinds":[1059], "#p":[own device key], "since": cursor − 48 h}`; cursors in `chat_relay_cursors_no_sync`, seen wraps in `chat_wraps_seen_no_sync` (pruned after 30 days); publish wraps for every device on every recipient card (`received::addresses`) and every own other device, to the recipient's Nostr-Relays (else own, US2 scenario 8) with `send_event_to`; `sent_at` when one Nostr-Relay of a recipient accepted; reconnect on `wakeups.relays`/`network` (outbox due at once); notifications forwarded by their own task, stored wraps fetched again every 10 minutes (loop in `delivery_run.rs`); `ensure_crypto_provider()` first; refresh incoming relay subscriptions after stored cards change
- [x] T036 [US2] Start and stop the service with the vault session: `chat::peer::service::start_for_active_instance` called from `src-tauri/src/instances/open.rs`, `create.rs`, `import.rs` under the vault gate's tracker and cancel token
- [x] T037 [US2] `src-tauri/src/chat/peer/receive.rs`: verified `message` → direct thread by derived id (created if missing; `state = request` handled in US5 — until then non-contacts are dropped), message row by derived id (check-then-insert, `inserted_by` = this device), attachments rows, `received_at`, `sort_at`
- [x] T038 [US2] `src-tauri/src/chat/peer/receipts.rs`: delivery receipt only from the device that inserted the row, read receipts from the device where the conversation was opened and only with `chat.receipts.read` on (FR-024), batched per conversation at most every 2 s, never to a blocked vault; incoming receipts set `delivered_at` / `read_at` once
- [x] T039 [US2] Command `chat_peer_send` (text only in this PR; `idempotencyKey` dedup), `chat_peer_resend`, `chat_peer_messages_list`, `chat_conversation_read` (sets `last_read_at` on the thread; the queuing itself in `src-tauri/src/chat/peer/send.rs`, the list with `before`/`limit` paging in `src-tauri/src/chat/peer/messages.rs`, FR-022) in `src-tauri/src/chat/peer/commands/messages.rs`
- [x] T040 [P] [US2] `src-tauri/src/chat/peer/settings.rs`: `chat.receipts.read` (vault, default `true`) and `chat.notifications` (device, default `true`) with typed accessors (invalid value reads as default); add device keys to `DEVICE_PREFERENCE_KEYS` in `src-tauri/src/storage/maintenance.rs`
- [x] T041 [US2] Extract the notification routing of `src-tauri/src/extensions/desktop.rs` (`on_action`, shown-id map, Android permission request) into `src-tauri/src/notifications/` with a typed target; extensions keep their behaviour (tests stay green)
- [x] T042 [US2] `src-tauri/src/chat/peer/notify.rs`: notification for a new message in a conversation that is not muted and not open in a focused window, while the vault is open; tap opens the chat at `thread/<id>` (FR-023)
- [x] T043 [P] [US2] `src/composables/usePeerConversation.ts` and `src/components/chat/PeerMessageList.vue`: messages ordered by `sortAt`, sender name/avatar (address book, else card name), time, own delivery state icons for waiting/sent/delivered/read/failed with "Erneut senden" and reason; the _read_ state is hidden when `chat.receipts.read` is off (FR-024, reciprocal)
- [x] T044 [US2] Wire sending in `src/components/chat/PeerConversation.vue` (text, 4,000-character counter, hints for card without Nostr-Relays); mark read on open
- [x] T045 [P] [US2] i18n `chat.delivery.*`, `chat.error.*` in de/en; actions `chat.peer.send`, `chat.peer.resend` (not agent-callable) in `src/lib/actions/chatActions.ts`
- [x] T046 [US2] Own-device addressing in `src-tauri/src/chat/peer/delivery.rs`: the own vault's current device list (the effective list used by `sync::foreign_auth` for `OwnVault`) minus this device, removed devices excluded; test in `delivery_tests.rs` that a removed own device gets no wraps and a newly linked one does
- [x] T047 [US2] Run quickstart A2–A4 and `pnpm check:chat-state`; record results in the PR

**Checkpoint**: PR C — text chat with contacts works offline and online, own devices complete.

---

## Phase 5: User Story 5 - Messages from unknown senders, and blocking (Priority: P2) (PR D)

**Goal**: unknown senders land in "Anfragen"; accept adds the contact; block silences.

**Independent Test**: B has A's card, A not B's; B writes; A sees a request; accept → contact; block →
further messages dropped (spec US5, quickstart A9).

- [x] T048 [P] [US5] Integration test `src-tauri/src/chat/peer/requests_tests.rs` (over a Nostr-Relay in the process, like `two_vaults_tests.rs`): US5 scenarios 1–6 (no notification sound and no text for requests, accept creates the contact with the carried card, decline removes silently and a later message is a new request, block drops messages and invitations without receipt and appears in the blocked list, sender never sees _read_ before acceptance)
- [x] T049 [US5] In `src-tauri/src/chat/peer/receive.rs` create direct threads from vaults without a stored, non-blocked card with `state = 'request'` and store the carried card on the member row; `verify.rs` lets such messages pass (blocked first, receipts of unknown vaults dropped) and `targets.rs` sends delivery receipts to the carried card
- [x] T050 [US5] Commands `chat_request_card` (the carried card for spec 060's preview: "Annehmen" parks it in the share inbox, the address book opens its preview, and `received::save` ends every request of that vault through `store::accept_requests_of`) and `chat_request_answer` (`decline` → delete locally; `block` → `received::block` + delete) in `src-tauri/src/chat/peer/commands/requests.rs` and `src-tauri/src/chat/peer/requests.rs`
- [x] T051 [US5] Read receipts suppressed for `state = request` in `src-tauri/src/chat/peer/send.rs` `read_up_to` (FR-043); notification for requests title-only "Neue Anfrage" and without sound in `notify.rs` (FR-040: `NotificationSpec.quiet`, iOS silent, Android channel `haex-quiet` of low importance; desktop notifications name no sound)
- [x] T052 [P] [US5] `src/components/chat/RequestBanner.vue` with "Annehmen", "Ablehnen", "Blockieren" (the last two confirmed first); accept opens the existing 060 preview (`src/components/contacts/ShareImport.vue` through the share inbox)
- [x] T053 [US5] Requests view in `ThreadSidebar.vue`: the entry "Anfragen" with the count switches the sidebar to the requests (no route of its own; a request opens at `contact/<id>` like any conversation)
- [x] T054 [P] [US5] i18n `chat.request.*` de/en; actions `chat.request.accept|decline|block` (not agent-callable)
- [x] T055 [US5] Deleting a contact keeps its conversation; new messages from that vault show as a request (edge case) — test in `requests_tests.rs`

**Checkpoint**: PR D.

---

## Phase 6: User Story 3 - Send files to a contact (Priority: P1) (PR E)

**Goal**: files as copies over a Blossom-Server; every receiving device downloads itself; blob deleted
after all confirmations.

**Independent Test**: send a file while both are online and while the recipient is closed; both arrive;
the blob is gone afterwards (spec US3, quickstart A6).

### Tests for User Story 3

- [x] T056 [P] [US3] In-process Blossom test server in `src-tauri/src/chat/peer/files/test_server.rs` (`cfg(test)`, on `hyper`, like the WebDAV test server of spec 050): in-memory blobs, `HEAD /upload` with configurable max size and `X-Reason`, `PUT /upload` checking a kind 24242 auth event (`t=upload`, `x`, `expiration`), `GET /<sha256>`, `DELETE /<sha256>` only by the uploading key; request log for privacy assertions
- [x] T057 [P] [US3] Tests in `src-tauri/src/chat/peer/files/crypto_tests.rs`: HXCF round trip for 0 B, 1 B, 1 MiB, 1 MiB + 1, 10 MiB; truncated, reordered, flipped segment and wrong last flag rejected; plaintext hash mismatch rejected
- [x] T058 [P] [US3] Tests in `src-tauri/src/chat/peer/files/blossom_tests.rs` against the T056 server: `HEAD /upload` limits and `X-Reason`, upload auth event fields, descriptor hash check, `404` → gone, delete only with the uploading key
- [ ] T059 [P] [US3] Integration test `src-tauri/tests/chat_files.rs`: US3 scenarios 1–3, 5, 6, 8 (receiver open, receiver closed and sender closed by then, deletion after every recipient device and every other own device sent `files`, progress events, refused over 100 MB and over the server limit, second own device downloads itself) and the 30-day sweep with an injected clock

### Implementation for User Story 3

- [x] T060 [US3] `src-tauri/src/chat/peer/files/crypto.rs`: HXCF v1 per contracts/blossom.md (magic, version 1, segment size 1 MiB, 8-byte nonce prefix ‖ u32 BE index, AAD `"HXCF1" ‖ last_flag`), AES-256-GCM (`aes-gcm` 0.11), streaming over segments in `spawn_blocking`
- [x] T061 [US3] `src-tauri/src/chat/peer/files/blossom.rs`: `HEAD /upload` (BUD-06), streamed `PUT /upload` (`Body::wrap_stream`), `GET`, `DELETE` with kind 24242 auth events (`t`, `x`, `expiration` + 10 min), fresh key per blob; pinned client from `src-tauri/src/remote_storage/http.rs` (HTTPS only, `http://127.0.0.1` in tests, no redirects, no proxy, 30 s connect, 5 min per transfer)
- [x] T062 [US3] `src-tauri/src/chat/peer/files/store.rs`: per-device encrypted folder `Chat` under `<app_local_data>/chat-files/<vault instance>/` created if missing (pattern `agent_browser::profile_store::ProfileStore`), files at `<attachment id>` (unique, so no conversation folder); writes through `files::encrypted::transfer::put_file` behind a semaphore of 1 (`ponytail:` whole file in memory, ≤ 100 MB, upgrade = streaming put); `chat_attachment_files_no_sync` states `pending`, `downloading`, `stored`, `failed`, `gone`
- [x] T063 [US3] `src-tauri/src/chat/peer/files/transfers.rs` (the metered limit joins with T064): on send, encrypt and upload every file before queuing the message (refuse > 100 MB or > server limit, offer a 056 file share); on receive, download when size ≤ automatic limit (`chat.download.autoLimit` 25 MB, `chat.download.autoLimitMetered` 5 MB on Android mobile data) else `pending`; verify both hashes; `chat-transfer` events throttled 100 ms; resume/restart after reopening (FR-037)
- [ ] T064 [US3] Metered-network detection for FR-036: `isActiveNetworkMetered` via `ConnectivityManager` in `src-tauri/plugins/haex-android/android/src/main/java/space/haex/vault/android/HaexAndroidPlugin.kt` (new command) and a Rust accessor `chat::peer::files::network::is_metered()` in `src-tauri/src/chat/peer/files/network.rs` that asks the plugin on Android and returns `false` on desktop; checked again before each automatic download; test the desktop branch in `network_tests.rs` and the Android branch in the emulator e2e (T108)
- [ ] T065 [US3] `files` receipts from every device that stored a file (field `device`) in `src-tauri/src/chat/peer/receipts.rs`; `chat_blobs_no_sync.pending_devices` = every device on every recipient card at send time plus own other devices
- [ ] T066 [US3] `src-tauri/src/chat/peer/files/sweep.rs`: `DELETE` when `pending_devices` is empty; sweep on vault open and every 6 h deleting blobs older than 30 days; failed deletes retried at the next sweep (`ponytail:` dead devices keep the blob until the sweep)
- [ ] T067 [US3] Local file cleanup for FR-008 in `src-tauri/src/chat/peer/files/store.rs`: on vault open and whenever `chat_attachments` changes (local delete or inbound sync, via the `vault_events` table report), delete local files and `chat_attachment_files_no_sync` rows whose attachment row no longer exists; test in `store_tests.rs` that deleting a conversation on one device removes the files on the other after sync
- [ ] T068 [US3] Commands `chat_attachment_download`, `chat_attachment_open` (via `files_open` with a chat source), `chat_attachment_open_system` (desktop only, via `files_open_system`), `chat_attachment_save` (`PickedFile`, `tauri_plugin_fs`, Android `content://`) in `src-tauri/src/chat/peer/commands/files.rs`; `chat_peer_send` accepts `files: PickedFile[]`
- [x] T069 [P] [US3] Setting `chat.blossom.server` (vault; default `none` until T104 sets the tested preset) and the automatic download limits in `src-tauri/src/chat/peer/settings.rs`; without a server attaching is not offered (FR-038)
- [ ] T070 [P] [US3] `src/components/chat/AttachmentBubble.vue` (done: name, size, type icon, progress, "Herunterladen" above the limit, new attempt after a failure, "Datei nicht mehr verfügbar", "Mit System-App öffnen" on a computer with `chat_attachment_open_system`, "Öffnen" in the viewer (`AttachmentViewer.vue`, `chat_attachment_open`/`_read_text`), "Speichern unter" (`chat_attachment_save`); open: `useChatTransfers.ts`): name, size, type icon, progress, "Herunterladen" above the limit, "Öffnen" (files `Viewer.vue`), "Mit System-App öffnen" (desktop), "Speichern unter" (`pickSaveTargetAsync`), "Datei nicht mehr verfügbar", retry
- [x] T071 [US3] Attachment picking in `PeerConversation.vue` (`pickManyAsync`; done), size check when attaching (`chat_attachment_size`; a file too large alone or together with the attached ones is refused with `chat.file.tooLarge` or `chat.file.tooLargeTogether` and the action "Als Dateifreigabe teilen", which opens the file browser; the send command still refuses too), hint to the chat settings without a Blossom-Server (US3 scenario 7; done)
- [ ] T072 [P] [US3] i18n `chat.file.*` de/en (done for the bubble and the attach control; open with T070)
- [ ] T073 [US3] Privacy test `src-tauri/tests/chat_privacy.rs`: across a run with text, files and a group, the `MockRelay` store and the test Blossom request log contain no plaintext, file content, names, group names or vault identities (SC-005, quickstart A11)

**Checkpoint**: PR E, in four PRs (plan.md): E1 = T056–T058, T060, T061; E2a = T062, T063, T069, the transfer scenarios of T059 and the send/download part of T068; E2b = T065–T067 and the deletion scenarios of T059; E3 = T064, the open/save part of T068, T070–T073.

---

## Phase 7: User Story 4 - Group conversations (Priority: P2) (PR F)

**Goal**: groups with invitations, any member adds/removes, leave, rename, convergent member list.

**Independent Test**: three vaults; group on A with B and C; accept; messages everywhere; B leaves and
gets nothing further (spec US4, quickstart A7, A8).

### Tests for User Story 4

- [ ] T074 [P] [US4] Property-style tests in `src-tauri/src/chat/peer/group_tests.rs`: for random op sequences (add, remove, leave, accept, decline, rename, picture) delivered in every permutation to every member, all members end with the same member list and meta (FR-056); ops by non-members at `at` ignored; tie-break by `op_id`
- [ ] T075 [P] [US4] Integration test `src-tauri/tests/chat_group_three_vaults.rs`: US4 scenarios 1–10 incl. a member who is not a contact of A, the limit of 32 members, messages not delivered to a member before `joined_at`, blocked member hidden for A only
- [ ] T076 [P] [US4] Soak test `src-tauri/tests/chat_group_soak.rs` (`#[ignore]`): a group of 10 vaults, 100 messages and 5 files from random members, every member receives everything (SC-008)

### Implementation for User Story 4

- [ ] T077 [US4] `src-tauri/src/chat/peer/group.rs`: reject future `group.op` timestamps more than five minutes ahead; apply accepted ops with LWW per member on `(state_at, state_op)` and per meta on `(meta_at, meta_op)`; any member may add or remove (no admins); each applied op inserts a `note` message `{op, by, member?, name?}`
- [ ] T078 [US4] Invitations: build `group.invite` in parts of ≤ 12 members (each with signed card, state, at, op, by), receive into `chat_group_parts_no_sync`, show once all `of` parts arrived, drop after 7 days (amended by spec 095: the parts are cut by size, since a ratchet message carries at most 20 KiB of plaintext, which fits about 9 members per part)
- [ ] T079 [US4] Addressing in `src-tauri/src/chat/peer/delivery.rs`: group messages to every `member` at send time (and ops additionally to `invited` and the affected vault), verifying non-contact members against the member row's card (R5, R9); card updates from messages update the member row (amended by spec 095: group addressing goes through the outbox of spec 095, one session per member device; nothing is wrapped directly)
- [ ] T080 [US4] Commands `chat_group_create` (≥ 2 contacts, ≤ 31 others), `chat_group_add`, `chat_group_remove`, `chat_group_leave`, `chat_group_rename`, `chat_group_picture` (≤ 12 KiB base64 in the op, ≤ 9 KiB stored), `chat_invitation_answer` in `src-tauri/src/chat/peer/commands/groups.rs`
- [ ] T081 [US4] Leaving or being removed sets the thread `state = 'closed'` (readable, composer disabled); deleting a group thread leaves first (FR-008, FR-055)
- [ ] T082 [P] [US4] `src/components/chat/GroupMembersPanel.vue`: members with state, "nicht in deinen Kontakten" + "Zu Kontakten hinzufügen" (060 preview with the member card), add from contacts, remove, leave, rename, picture
- [ ] T083 [US4] Group creation in `NewConversationDialog.vue`; invitation prompt ("Annehmen"/"Ablehnen") in `PeerConversation.vue` / `RequestBanner.vue`; note messages rendered in `PeerMessageList.vue`; per-member delivery detail for own messages
- [ ] T084 [P] [US4] i18n `chat.group.*` de/en; actions `chat.group.*` (not agent-callable)

**Checkpoint**: PR F.

---

## Phase 8: User Story 6 - Pass on a contact in the chat (Priority: P2) (PR G)

**Goal**: "Im Chat senden" in the share dialog; contact card bubble with preview and import.

**Independent Test**: share a contact into a conversation, receive it, add it from the preview, see it
with its photo in the address book (spec US6).

- [ ] T085 [P] [US6] Tests in `src-tauri/src/chat/peer/commands/messages_tests.rs`: a contact attachment carries the 060 share text with the chosen fields; a photo too large for the wrap goes as a file attachment referenced by index; receiving opens the preview data
- [ ] T086 [US6] Contact attachments in `chat_peer_send` (`contacts: ContactShareBuildArgs[]` → `contacts_share_build`), photo full size via the file path of US3 when needed (contracts/nostr-chat.md)
- [ ] T087 [P] [US6] `src/components/chat/ConversationPicker.vue` and target "Im Chat senden" in `src/components/contacts/ShareDialog.vue` (FR-060)
- [ ] T088 [P] [US6] `src/components/chat/ContactCardBubble.vue`: opens the 060 preview with "Neu anlegen" / "Zusammenführen" and the photo (FR-061); attach-contact entry in the composer
- [ ] T089 [P] [US6] i18n `chat.contact.*`, `contacts.share.toChat` de/en; extend `scripts/check-contacts-*.ts` for the new target

**Checkpoint**: PR G.

---

## Phase 9: User Story 7 - The agent and contact conversations (Priority: P3) (PR H)

**Goal**: agents read only with a grant and send only after confirmation; same rules over MCP.

**Independent Test**: read with grant off (asks), allow, read; send → dialog; decline (nothing sent);
confirm (sent) (spec US7, quickstart A10).

- [ ] T090 [P] [US7] Tests in `src-tauri/src/chat/peer/agent_actions_tests.rs`: no read without grant; denied conversation looks absent; "Einmal" holds for one call; "Immer" per conversation and `*`; file names visible, file content only with the agent file permission; send always asks, refused on timeout (120 s) or "Nein"; group/request/block/settings actions not reachable (FR-070–FR-073, SC-010)
- [ ] T091 [P] [US7] MCP tests in `src-tauri/src/mcp_server/` test files: scope `chat.contacts.read` required for both read actions, send reachable only with it and still confirming (FR-074)
- [ ] T092 [US7] `AgentFileKind::ContactChats` (targets `*` or `thread:<id>`) in `src-tauri/src/files/permissions.rs`; `ask_contact_chats` in `src-tauri/src/files/agent/prompt.rs`; dialog branch in `src/components/files/AgentPermissionDialog.vue`; settings display in `src/components/settings/AgentFilesSetting.vue` and `agents/AgentDetailView.vue`
- [ ] T093 [US7] Native executor `src-tauri/src/chat/peer/agent_actions.rs` for `chat.contacts.conversations.list` and `chat.contacts.messages.read` (`limit ≤ 100`, serves external agents; refusals mapped to not-found like `contacts::agent::hidden`), registered in `src-tauri/src/lib.rs`
- [ ] T094 [US7] `src-tauri/src/chat/peer/agent_send_confirm.rs` (pattern `contacts/agent_share_confirm.rs`): event `chat-send-confirm-request` with agent, conversation, recipients, exact text and attachments, 120 s timeout, command `chat_send_confirm_answer`; action `chat.contacts.message.send` with `confirming_action_ids`
- [ ] T095 [P] [US7] `src/components/chat/SendConfirmDialog.vue` mounted in `src/pages/workspace/[instance].vue` beside `ShareConfirmDialog`
- [ ] T096 [US7] Action definitions `chat.contacts.conversations.list`, `chat.contacts.messages.read`, `chat.contacts.message.send` (`agentCallable`, `runner: 'native'`, send `confirmsItself: true`) in `src/lib/actions/chatActions.ts`; scope descriptions in `src/lib/actions/scopes.ts`; MCP data scope `chat.contacts.read` in `src-tauri/src/mcp_server/grants.rs`; run `scripts/check-agent-actions.ts`, `check-mcp-actions.ts`
- [ ] T097 [P] [US7] i18n `chat.agent.*`, `files.agentPermission.contactChats.*` de/en

**Checkpoint**: PR H.

---

## Phase 10: User Story 8 - Chat settings (Priority: P3) (PR I)

**Goal**: settings category "Chat"; upload key; tested presets.

**Independent Test**: change each setting and see its effect on the next message or file (spec US8).

- [ ] T098 [P] [US8] Tests in `src-tauri/src/chat/peer/settings_tests.rs`: defaults, invalid values read as default, `none` server, device vs vault scope
- [x] T099 [US8] Vault preferences through `validate_value`; `chat_blossom_check` probes with the same signer as uploads. The `chat_blossom_key*` commands create or select a password-manager entry tagged `haex-blossom`, expose its npub and store only its id in `chat.blossom.keyEntry` (R12).
- [x] T100 [US8] Settings category `chat` in `src/lib/settings/registry.ts` (`SettingsCategoryId`, `SETTINGS_CATEGORIES`, `SETTINGS_LOCATIONS`), view mapping in `src/components/wm/appRoutes.ts`; `scripts/check-settings.ts` expects seven categories
- [x] T101 [US8] `src/components/settings/ChatView.vue` with the Blossom server and probe, read receipts, automatic download limit, notifications and the upload key. The settings apply on selection. The upload-key row supports creation, selection, copying the npub and clearing the selection. Presets wait for T104.
- [x] T102 [P] [US8] i18n `settings.categories.chat.*`, `settings.chat.*` de/en, including the upload key.
- [x] T103 [US8] Mute in the conversation header and list context menu (`chat-two-vaults` drives the menu); muted conversations count unread but never notify (US8 scenario 5)

**Checkpoint**: PR I part 1.

---

## Phase 11: Polish & Cross-Cutting Concerns (PR I)

- [ ] T104 Test the public Blossom-Servers for the preset list (quickstart M13): upload an encrypted 20 MB blob anonymously, `HEAD` limits, `DELETE`; put only passing servers into the presets next to the default Nostr-Relays (`src-tauri/src/sync/servers.rs` or `chat/peer/settings.rs`); if none passes, default `none` with the settings hint; record the results in research.md R12; then set the default of `chat.blossom.server` to the first passing preset (replaces the `none` default of T069)
- [x] T105 [P] `src-tauri/src/bin/e2e_blossom.rs` behind feature `e2e` (the in-memory `BlossomTestServer` of the unit tests, public with the feature; `hyper` is already a dependency; prints its address, port from `HAEX_E2E_BLOSSOM_PORT`), and a helper in `scripts/e2e/lib/blossom.ts` like `nostr-relay.ts`, as `ctx.blossomServer()`
- [ ] T106 E2E scenario `scripts/e2e/scenarios/chat-two-vaults.test.ts` (model `extension-peers.test.ts`): text both ways, a long text as a file over the Blossom-Server, _read_ state (written, not yet run on CI); `chat-files.test.ts` (written, not yet run on CI) covers the hint, the attach button, a 5 MB file and a file above the automatic limit with the tap; open: request accept (quickstart A13)
- [ ] T107 [P] E2E scenario `scripts/e2e/scenarios/chat-group.test.ts` with three vaults (create, accept, message, leave)
- [ ] T108 [P] Android e2e: notification on a new message while backgrounded (extend `android-notifications.test.ts`), download limit on metered network if the emulator can simulate it
- [ ] T109 Update spec 060's "spätere Messenger-Spec" references to point at spec 072 in `specs/060-contact-sharing/spec.md`; set ADR 0024 to accepted
- [ ] T110 Run the full quickstart automated list A1–A13 and fix findings; in the e2e scenario of T106 measure and record SC-002 (95 % < 5 s with both open), SC-003 (< 30 s after opening), SC-004 (< 30 s after reconnect) and SC-007 (10 MB file < 1 min, blob gone < 1 min after confirmation)
- [ ] T111 Manual run M1–M13 on Linux, Windows, macOS and Android (SC-011); record results in the PR, including SC-009 (first message from the address book in < 20 s)

---

## Phase 12: Long messages (Priority: P1) (PR L)

**Goal**: A text of any length up to 1,000,000 characters can be sent, in conversations and as a note
(FR-012, FR-012a, R2 amendment of 2026-11-20); design in
[docs/plans/2026-11-20-long-messages-design.md](../../docs/plans/2026-11-20-long-messages-design.md).
Needs the send and download backend of PR E (merged); not the attachment window of E3.

### Tests for long messages

- [x] T123 [P] Tests in `src-tauri/src/chat/peer/send_tests.rs`, `envelope_tests.rs` and `long_text_tests.rs`: a text that fits goes inline without a character limit; a text of 4-byte characters and one full of quotes and newlines (doubled by escaping) fall to a file; the preview is ≤ 1,000 characters cut at a word boundary; 1,000,000 characters are accepted, 1,000,001 refused with `chat.error.tooLong`; a note takes 100,000 characters and refuses 1,000,001; without a Blossom-Server nothing is queued (`chat.file.noServer`)
- [x] T124 [P] Tests in `src-tauri/src/chat/peer/long_text_tests.rs` (two vaults over a mock relay and the test Blossom-Server): the receiver stores the preview and an `inline` attachment and gets the text by automatic download; the marker is ignored for another type or above 4 MB; a retry with the same key sends once
- [x] T125 [P] Tests in `src-tauri/src/chat/peer/long_text_tests.rs` for `ChatFiles::text`, which `chat_attachment_text` calls: returns the text of a stored `inline` attachment, refuses a file that is not `inline`, answers the state when the file is not stored yet, refuses text that is not UTF-8

### Implementation for long messages

- [x] T126 `src-tauri/src/chat/peer/envelope.rs`: `MAX_TEXT_CHARS` becomes the upper bound of 1,000,000 (keep the rumor and wrap limits), `FileAttachment.inline` (`#[serde(default, skip_serializing_if)]`), preview length, `chat.error.tooLong`; a receiver honours `inline` only for `text/plain` ≤ 4 MB
- [x] T127 Migration `chat_attachments.inline` in `src-tauri/src/identity/migrations_chat_contacts.rs`, written by `receive::insert_attachments`, read for `ChatPeerAttachment.inline`; regenerate the binding and run the trailing-space `sed` of CI on `src/types/bindings/*.ts`
- [x] T128 `src-tauri/src/chat/peer/send.rs` (`fits_inline`, shared `queued_content` also checking the 20 KiB ratchet plaintext of spec 095), new `long_text.rs` and `commands/messages.rs`: `chat_peer_send` checks with the own card and a trial wrap whether the text fits; if not, builds `message.txt` as `Picked` and sends it through `ChatFiles::send` with the preview as `text` and `inline`, including when the user also attaches files; notes check only the upper bound
- [x] T129 Command `chat_attachment_text` in `src-tauri/src/chat/peer/commands/files.rs` (only for `inline` attachments), registered in `src-tauri/src/lib.rs`
- [x] T130 Frontend: `src/composables/usePeerConversation.ts` keeps one mirror of the upper bound; `PeerConversation.vue` shows the counter only near it and locks sending over it (notes and contacts share the bound); new `src/components/chat/PeerMessageText.vue` (clamp of ~12 lines, "Weiterlesen"/"Weniger anzeigen", size, progress from `chat-transfer`, retry, gone) used by `PeerMessageList.vue`
- [x] T131 [P] i18n `chat.peer.readMore`, `chat.peer.readLess`, `chat.peer.textGone`, `chat.error.tooLong`, counter text in `src/i18n/locales/de.json` and `en.json`
- [x] T132 Checks: `scripts/check-chat-long-text.ts` for what "Weiterlesen" offers by the state of the file (`src/lib/chat/longText.ts`, part of `check:chat-state`; the CSS clamp is not testable without a DOM), all `check:*`, `pnpm lint`, `pnpm typecheck`, `pnpm typecheck:scripts`, `pnpm format:check`; targeted `cargo test` and clippy including the Android target

**Checkpoint**: A 100,000-character text goes to a contact and to "Ich", shows collapsed on every device
and fully after a click.

---

## Phase 13: Files up to 200 MiB (Priority: P1) (PR M)

**Goal**: A chat file of up to 200 MiB is sent and received on every platform while a transfer holds a
few segments in memory (FR-034, R14 amendment of 2026-11-21); design in
[docs/plans/2026-11-21-large-files-design.md](../../docs/plans/2026-11-21-large-files-design.md). No new
file format and no migration.

### Tests for large files

- [x] T133 [P] Tests in `src-tauri/src/chat/peer/files/crypto_tests.rs`: the streaming sealer equals `encrypt` byte for byte (empty file, one segment, a segment boundary, three segments), and a reader that fails midway fails the seal.
- [x] T134 [P] Tests in `src-tauri/src/chat/peer/files/blossom_tests.rs`: a stalled upload and a stalled download fail after the stall time, a slow one that keeps moving does not; the total bound scales with the size; an upload is a stream, not one buffer.
- [x] T135 [P] Tests in `src-tauri/src/files/encrypted/transfer_tests.rs`: the streaming put equals `put_file` for the same bytes; nothing shows before the commit; an abandoned put leaves no content object.
- [x] T136 [P] Tests in `src-tauri/src/chat/peer/files/transfers_tests.rs` and `long_text_tests.rs`: two vaults send a file of more than one store part (9 MiB) over the test Blossom-Server, intact on both sides; a source that changes between the passes fails with `chat.file.changed` and queues nothing; a failed hash on receive leaves no stored file.

### Implementation for large files

- [x] T137 `src-tauri/src/chat/peer/files/crypto.rs`: `MAX_PLAINTEXT` 209,715,200; a streaming sealer that takes a reader and answers segments; `encrypt` stays for small inputs.
- [x] T138 `src-tauri/src/chat/peer/files/blossom.rs`: `upload` takes a body stream with a known hash and length; `download` writes to a sink; stall timeout plus the size-scaled total (contracts/blossom.md).
- [x] T139 `src-tauri/src/files/encrypted/transfer.rs`: a streaming put next to `put_file`; `src-tauri/src/chat/peer/files/store.rs`: `put_stream`, with per-attachment writes serialized and the semaphore guarding first-time folder creation only.
- [x] T140 `src-tauri/src/chat/peer/files/transfers.rs`, `commands/files.rs`: `Picked` has a source (bytes or a picked file opened per pass); send in three passes (measure, upload, own copy); receive writes while it downloads and commits after the check; `MAX_MESSAGE_PLAINTEXT` bounds the sum of a message's files at the new limit.
- [x] T141 [P] i18n `chat.file.tooLarge`, `chat.file.changed` and `chat.file.unreadable` in `src/i18n/locales/de.json` and `en.json`.
- [x] T142 Checks: `pnpm check:*`, `typecheck:scripts`, clippy for the host and `aarch64-linux-android`; the memory bound is shown by construction (T135: parts are at the storage before the commit), not by a measurement.

**Checkpoint**: A 200 MiB file goes to a contact and arrives, on desktop and on a phone, with the
process well below the file's size in memory.

---

## Phase: Notes are sent like messages (FR-002b, changed 2026-11-25)

**Goal**: A note, with or without files, reaches the user's other devices as a gift wrap and over the
Blossom-Server, also when the sending device is offline by then. The sync of the own devices stays a
second way to the same row.

### Tests for notes over Nostr

- [ ] T143 [P] Tests in `src-tauri/src/chat/peer/notes_tests.rs`, `send_tests.rs` and `envelope_tests.rs`: a note queues an outbox row for the own vault and no delivery row; `to.note` round-trips; a note with a long text falls to `message.txt` like a message; a note with attachments is accepted; with no other own device nothing is published and the note is stored.
- [ ] T144 [P] Tests in `src-tauri/src/chat/peer/own_devices_tests.rs` and `verify_tests.rs`: a second own device stores a note it receives in the notes (same row as the sync's), causes no receipt and no notification; a `to.note` from another vault, or naming another vault, is dropped.
- [ ] T145 [P] Scenario in `scripts/e2e/scenarios/chat-files.test.ts`: a note with a file is sent on one own device, that device goes offline, and the second own device receives text and file.

### Implementation for notes over Nostr

- [ ] T146 `src-tauri/src/chat/peer/envelope.rs`, `verify.rs`, `receive.rs`: `To::Note`, accepted only from an own device for the own vault, stored in the notes.
- [ ] T147 `src-tauri/src/chat/peer/send.rs`, `long_text.rs`, `commands/messages.rs`, `files/transfers.rs`: a note is queued for the own vault with its attachments and the long-text rule of a message; the Blossom checks apply to it.
- [ ] T148 `src/components/chat/PeerConversation.vue`, `usePeerConversation.ts`: files can be attached to a note (with a Blossom-Server), the counter and send lock follow the message rule.
- [ ] T149 [P] i18n: drop `chat.file.notInNotes`; docs in the in-app texts if they name the notes as vault-only.
- [ ] T150 Checks: `pnpm check:*`, `typecheck`, clippy for the host and `aarch64-linux-android`.

**Checkpoint**: Quickstart: write a note with a file on the laptop, close the laptop, open the phone:
text and file are there.

---

## Phase: List entries like Signal (FR-001, changed 2026-11-26)

**Goal**: An entry of the chat's list is larger, shows two lines of the last message, a small
human-friendly time at the top right and the delivery state of an own last message.

- [ ] T151 [P] Tests: `src-tauri/src/chat/peer/store_tests.rs` (the list's preview runs the lines together, `last_delivery` follows waiting, sent, delivered and is empty when the newest message is someone else's) and `scripts/check-chat-list-time.ts` (the time rules).
- [ ] T152 `src-tauri/src/chat/peer/store.rs`, `messages.rs`: `Conversation.last_delivery`, a two-line preview; regenerate `ChatConversation.ts`.
- [ ] T153 `src/lib/chat/listTime.ts`, `src/composables/useListTime.ts`, `ListRowBody.vue`, `DeliveryMark.vue`, `PeerListItem.vue`, `AgentListItem.vue`, `SearchHits.vue`, `contacts/Avatar.vue`: the layout, the relative time, the shared delivery mark; i18n `chat.list.time.*`.
- [ ] T154 Checks: `pnpm check:chat-state`, `typecheck`, `lint`, `format:check`, the store tests.

---

## Phase: User Story 9 - Write while the agent is answering (Priority: P2) (PR Q, added 2026-11-28)

**Goal**: Enter queues a message while the agent answers, Ctrl+Enter or the chip's "Jetzt senden"
injects it into the running turn before the next model call; chips above the input field, per
conversation, each with an X; a stop interrupts only the running turn and the queue goes on afterwards,
an error returns the texts to the input field, closing the app discards everything (FR-090 to FR-107).
Amends research R20: this PR touches `chat/turn/` and `ChatState` (R22).

**Independent Test**: a scripted model with two tool rounds: queue two messages with Enter (they go out
as two turns in order), inject one with Ctrl+Enter and promote another with the button after round one
(stored between tool rows and answer, seen by the third model call), stop a turn with chips in two
conversations (only that turn is interrupted; the chips of both conversations go out afterwards, in
order, none lost, none twice), fail a turn with two chips (both texts in the field, nothing sent) (spec
US9, SC-012 to SC-017).

**Sequencing**: T161 edits `src-tauri/src/chat/turn/fit.rs`; start it after the ghost-header change of
spec 086 FR-012 has merged, since both change that file. **Order relative to spec 068**: PR Q needs
neither T009 (`TurnSlots`, `src-tauri/src/chat/turn_slots.rs`, `operation` as RwLock) nor T015 (streams
keyed by turn id) and can ship first; as of 2026-11-28 there is no `TurnSlot` in `src-tauri`. T159 and
T163 are written so that 068 only moves things: the inbox is a field per running turn (a map keyed by
thread id until T009, a field of `TurnSlot` after it), and the queue drains per conversation on that
conversation's `chat-turn-complete`. If T009 lands first, T159 puts the inbox into the slot; if PR Q
lands first, T009 moves the map into `TurnSlot` and T015 replaces the single `busy` and streaming refs
the queue reads (T166, T168).

As built (2026-11-28): PR Q is stacked on the branch of 068 PR B (#1196, #1197), which contains T009, so
the inbox is a field of `TurnSlot` from the start and the map variant was never built. A stop reaches the
turn through the slot, as the review fixes of #1196 changed it (a stop of a new conversation targets its
turn through the send key); the inbox is left alone by it and closes with the turn.

### Tests for User Story 9

- [x] T155 [P] [US9] Tests in `src-tauri/src/chat/turn/inbox_tests.rs` (open and close, order, a closed inbox answers _no running turn_, withdraw before and after taken, entry for another conversation, a model that cannot take injections answers _no running turn_, an injection with the key of a queued entry is stored once) and the integration test `src-tauri/tests/chat_tool_loop_inject.rs` with a scripted model: injection after round one is stored after the tool rows with the right parents and is in the request of the next step as a plain user message (SC-013, FR-099); attachments of an injected message are read like a typed send and an unreadable one is left out and named (FR-096); a turn ending without another step gives the entry back unstored (FR-097); a waiting approval is untouched (FR-101); the round-cap wrap-up takes none (FR-096); a replay of the key returns the original row and starts no turn (FR-098); a stop during an open round stores no round rows, takes no injection and gives the entries back unstored (FR-103); a stop right after an injection leaves the row in the history and reports it once; an entry taken in and a stop landing together is stored and reported exactly once or given back unstored, never both and never neither (FR-103); a history rebuilt for a later turn reads user rows between tool rows (FR-098)
- [x] T156 [P] [US9] `scripts/check-chat-queue.ts` for the pure logic of T163 and T167 (typing order, limit of 10 per conversation, each conversation drains in typed order after its own turn ended, with no order assumed across conversations, a stop touches no entry and the first one starts the next turn afterwards, an unconsumed injection keeps its place and loses its mark, promotion keeps the key, no promotion for a delegate, another conversation or a model that cannot take it, Enter fallback, the return after an error: typed order, blank line between texts, attachments attached again once each, an existing draft last, a conversation that is not open holds its texts until opened, stable idempotency keys), added to `check:chat-state` in `package.json`
- [ ] T157 [P] [US9] Tests in `src-tauri/src/chat/turn/fit_tests.rs`: the results before an injected user message at the end of the request still count as the latest round and are not left out (FR-100); an 8,192-token model with an injection after a large result is never refused by the engine (SC-015, with the local test engine of spec 086) _Open: the fit tests for FR-100 are written and pass (estimate only); the run against the local test engine of spec 086 (SC-015) is not done._
- [ ] T158 [P] [US9] e2e scenario `scripts/e2e/scenarios/chat-message-queue.test.ts` with the scripted model the other chat scenarios use: Enter queue order, Ctrl+Enter injection, "Jetzt senden" promotion, X on a queued and on a marked chip, chips only in their conversation, a stop interrupts the turn and the chips go out afterwards in order, an error returns the texts and attachments to the field (SC-012 to SC-017), diagnostics per the rule that tests name what they saw _Open: written (`scripts/e2e/scenarios/chat-message-queue.test.ts`), not run; e2e runs only on `main` in CI, so the first run has to be read from its failure material._

### Implementation for User Story 9

- [x] T159 [US9] `src-tauri/src/chat/turn/inbox.rs` (graphify check first, record the candidates): `Inbox { open, entries }` per running turn, never one for the chat: until T009 a `Mutex<HashMap<Uuid, Inbox>>` in `ChatState` keyed by thread id (inserted in `start_turn` (`src-tauri/src/chat/send.rs`) where the operation is taken, removed at every end of `run_turn` before the operation guard drops), after T009 a field of `TurnSlot`; `chat_inject_message` finds the inbox by the conversation
- [x] T160 [US9] `src-tauri/src/chat/turn/inject.rs` and the injection point in `src-tauri/src/chat/turn/tool_round.rs` (after `gate_offer` and the round cap check, before `RoundOutcome::Continue`; `tool_round.rs` is at 491 lines, so the work lives in `inject.rs`): take the entries in order, store each as a user row (existing `persist_message` and `msg_store::insert_message`, `bump_created_at`, parent from `parent_id`, the key as idempotency key), make it the new parent, push a plain user `LlmMessage`, read attachments with the one function `start_turn` uses (extract it from `send.rs`, no second copy), run `fit::fit` once as `append_round_to_request` does, emit `chat-message-injected`; none before `wrap_up`; the entries are taken, stored and reported inside the turn task, which a stop can only reach through the cancel token, so a stop cannot split taking from storing; the inbox closes in `finish_turn_as`, `end_cancelled` and `fail` and hands back what was not taken
- [x] T161 [US9] `src-tauri/src/chat/turn/fit.rs`: `latest_from` treats a user message directly after tool results at the end of the request as part of the open round (FR-100); see Sequencing
- [x] T162 [US9] Commands `chat_inject_message` and `chat_withdraw_injection` in `src-tauri/src/chat/commands.rs` (both Ctrl+Enter and the chip button call the first, the button with the entry's own key), event `chat-message-injected` in `src-tauri/src/chat/events.rs`, registration in `src-tauri/src/lib.rs`, ts-rs types, a section in `contracts/ipc.md`, wrappers in `src/composables/useChat.ts`
- [x] T163 [US9] `src/lib/chat/messageQueue.ts` (pure queue: entries per conversation, order by typing time within a conversation, limit per conversation, drain one at a time per conversation, return after an error, promotion state) and `src/composables/useMessageQueue.ts`; wire into `useComposer.ts` (`send` enqueues while any turn runs), `useChatTranscript.ts` (`applyTurnComplete` drains the entries of the conversation whose turn ended, after `busy` is cleared; `chat-message-injected` removes the chip and refreshes the list), `useAgentModelState.ts` (`composerInputDisabled` and `sendDisabled` no longer block typing and queueing while busy)
- [ ] T164 [US9] `src/components/chat/ComposerShell.vue`: `onEnter` keeps its composition guard, Ctrl+Enter emits `sendNow` (`@keydown.enter.ctrl.exact`), Shift+Enter stays a line break; contact, group and note conversations (`PeerConversation.vue`) keep today's behaviour (FR-105); new `src/components/chat/MessageQueueChips.vue` in the `above` slot of `Composer.vue`: chips of the open conversation only, an X with a label on every chip (queued and "Wird eingefügt"), a button "Jetzt senden" with a label only where injection is offered (T166), no success lines, toast for "Warteschlange voll"; use haex-ui buttons; i18n `chat.queue.*` de/en _Open: built (`MessageQueueChips.vue`, `Composer.vue`, `ComposerShell.vue`, `chat.queue.*` de/en); typecheck, `check:templates` and the replay in `check-chat-queue-flow.ts` pass, but it has not been seen in the running app (M14)._
- [x] T165 [US9] Adapter check: a user message directly after tool results, for the local engine (`src-tauri/src/llm/llamacpp/roundtrip_tests.rs`, the chat templates of Gemma and Qwen) and for the Anthropic and OpenAI-compatible request builders (their existing test files); an adapter that cannot take it is changed or reported as not injectable (T166), and the message is queued as the next turn instead (FR-102); the reason this task exists: some chat templates and provider APIs may reject or mishandle a user message placed directly after tool results
- [x] T166 [US9] Where injection is offered: the loaded model's info carries a flag `injectable` (false for a delegate, `isDelegateModel` in `useAgentModelState.ts`, and for an adapter that failed T165); the window shows the button and honours Ctrl+Enter only when the flag is true and the chip's conversation is the one whose turn runs (`streamingThreadId`); otherwise Ctrl+Enter acts as Enter and the button is not shown (FR-102, FR-106)
- [x] T167 [US9] The return after an error and the drain after a stop (`src/lib/chat/messageQueue.ts`, `useComposer.ts`, `useChatTranscript.ts`, `useThreadSidebar.ts`): on a turn ending with an error the conversation's entries leave the queue and their texts and attachments go into the input field by FR-107 (typed order, blank line between, attachments attached again once each, an existing draft after them); for a conversation that is not open they are held with it and applied when it is opened; on a stop, the window's abort changes nothing in the queue and `applyTurnComplete` for the cancelled turn drains it like a normal finish (FR-094, FR-103); marks "Wird eingefügt" of entries the turn did not take are reset
- [x] T168 [US9] `src/composables/useComposer.ts`: `send` takes the conversation explicitly instead of the open one, so the drain can send an entry into its own conversation when that is not the open one (its turn ended while another was open); check `pendingSend`, `turnSetupPending`, the placeholder rows in `messagesByThread` and `chat.useSessionModelAsync` for that case (it loads the conversation's session model without asking, see the spec's Assumptions)
- [ ] T169 [US9] Checks: `pnpm check:chat-state`, `typecheck`, `lint`, `format:check`, `pnpm generate:ts-types` (revert stray whitespace in `src/types/bindings/`), clippy for the host and `aarch64-linux-android`, `cargo test` for `inbox`, `inject`, `fit` and `chat_tool_loop_inject` only (`-j 4`); add a manual step to `quickstart.md` (Ctrl+Enter and "Jetzt senden" during a long tool turn on a real model, a failed turn returning two texts) _Open: `check:chat-state`, `typecheck`, `typecheck:scripts`, `lint`, `format:check`, `cargo fmt --check`, clippy for the host (both feature sets) and the `inbox`, `inject`, `fit` and `chat_tool_loop_inject` tests were run; clippy for `aarch64-linux-android` and `pnpm generate:ts-types` (no ts-rs type changed) were not; the manual step is M14 in `quickstart.md`._

**Checkpoint**: PR Q: write while the agent answers; nothing typed is lost or sent twice.

---

## Dependencies & Execution Order

- **Setup (T001–T003)** → **Foundational (T004–T008)** → US1 (PR B).
- **PR B2** (list revision) needs PR B; independent of C–I.
- **US2 (PR C)** needs PR B. Everything after needs PR C (transport).
- **US5 (PR D)**, **US3 (PR E)** need PR C; independent of each other.
- **US4 (PR F)** needs PR C (group pictures go inline, ≤ 16 KiB base64 (R2)); file messages in groups work once PR E is merged.
- **US6 (PR G)** needs PR C; large photos need PR E.
- **US7 (PR H)** needs PR C (read) and works for files after E.
- **US8 (PR I)** needs PR E (Blossom settings) and finishes T069's default via T104.
- **Long messages (PR L)** needs PR E2a (merged); independent of the rest.
- **Message queue (PR Q)** needs only the agent chat of PR B; T161 waits for the ghost-header change of spec 086 (same file); independent of PR C–M and of spec 068 T009/T015, which it can precede (see its Sequencing note).
- Merge order: B → C → D → E → F → G → H → I; PR L any time after E.

### Within each story

- Tests first where listed; they must fail before the implementation.
- Store/envelope before services; services before commands; commands before UI.

## Parallel Opportunities

- Phase 1: T002, T003 together; Phase 2: T006, T008 alongside T007.
- PR B: T013, T017, T018, T020, T021 in parallel after T011/T014.
- PR C: all tests T023–T029 in parallel; T040, T043, T045 alongside the service work.
- PR E: T056–T059 in parallel; T069, T070, T072 alongside T060–T068.
- PR F: T074–T076 in parallel; T082, T084 alongside T077–T081.
- PR Q: T155–T158 in parallel; T165 alongside T159–T160; T163, T164, T167 and T168 alongside the commands of T162.

### Parallel example (PR C)

```text
Task: "Tests for wrap in src-tauri/src/chat/peer/wrap_tests.rs" (T024)
Task: "Tests for verify in src-tauri/src/chat/peer/verify_tests.rs" (T025)
Task: "Tests for outbox in src-tauri/src/chat/peer/outbox_tests.rs" (T026)
Task: "Integration test src-tauri/tests/chat_two_vaults.rs" (T027)
```

## Implementation Strategy

### MVP

PR B (US1) is shippable on its own (one list, agent unchanged) but not useful to contacts. The first
user-visible value is **PR B + PR C**: text chat with contacts, offline delivery, own devices. Stop and
validate (quickstart A3, A4, M2–M4) before files.

### Incremental delivery

B → C (MVP) → D (safety against unknown senders) → E (files) → F (groups) → G (contact share) → H
(agent) → I (settings, presets, e2e, platforms). Each PR is merged before the next one starts.
