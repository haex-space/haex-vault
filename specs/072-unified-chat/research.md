# Research: One chat for the agent and for contacts, delivered over Nostr

Spec: [spec.md](./spec.md). Code facts come from the graph and reads on `f54cb1e9` (main, 2026-10-31).
Paths are relative to `src-tauri/src/` unless they start with `src/`, `specs/` or `docs/`.

## R1 Message transport: stored NIP-59 gift wraps to device keys

**Decision**: Every chat event is a rumor inside a seal inside a gift wrap of kind **1059** (stored by
Nostr-Relays), exactly the layers of spec 051's contract
([nostr-invite.md](../051-phone-contacts/contracts/nostr-invite.md)):

- the gift wrap is signed by a one-time key and encrypted (NIP-44 v2) to one **device key** of the
  recipient; tag `p` = that device key; `created_at` randomly up to 48 h in the past (NIP-59);
  tag `expiration` (NIP-40) = 30 days, so Nostr-Relays may drop it after the pickup window;
- the seal (kind 13) is signed by the sender's **device key** and encrypted to the same device key;
- the rumor is unsigned; its kind and JSON content are this spec's (contract
  [nostr-chat.md](./contracts/nostr-chat.md)).

The wrap is built with the existing `sync::presence::wrap_payload` / `unwrap_rumor` (presence.rs:225-305)
after generalising them: wrap kind and `created_at` tweak become parameters (presence keeps 21059 and
the real time), and the size limit becomes an argument (presence keeps 16 KiB). Built in PR C1 as
`sync::gift_wrap` (`WrapShape`, `wrap_shaped`, `unwrap_shaped`), which presence and the chat both call.

**Rationale**: device keys exist on every device (`sync::keys::DeviceKeys`, keys.rs:64) and are valid
Nostr keys; the vault identity's secret is only on main devices, so addressing the vault key would
exclude linked devices (spec Assumptions). The 051 contract and ADR 0014 already chose these layers;
one implementation of wrapping (presence) is reused instead of a second (constitution "one
implementation per rule"). nostr 0.45 is in the tree with `nip44` and `nip59` (Cargo.toml:135).

**Alternatives considered**:

- NIP-17 kind 14/15 rumors addressed to a person's npub: interoperable, but needs the vault secret on
  every device or a new shared chat key; interop was ruled out (Clarifications 2026-10-31).
- nostr's own `EventBuilder::gift_wrap`: equivalent, but a second wrapping path next to presence's; the
  generalised presence functions keep one.
- Ephemeral kind 21059 (as presence): Nostr-Relays never store it, so no offline delivery.

## R2 Event size and text limit

**Decision**: A gift wrap must be ≤ **60 KiB**. Two NIP-44 layers pad and base64 the payload twice
(the padding rounds up to steps of 4 KiB and 8 KiB, base64 adds a third each), so the rumor content may
be ≤ **24 KiB**; 32 KiB grows to about 76 KiB and does not fit (measured in PR C1). Text is limited to
**4,000 characters** (≤ 16 KiB UTF-8 worst case); the rest of the budget holds the sender's card (R5)
and attachment metadata. Sending wraps the rumor once on trial, so a rumor whose escaping still
pushes the wrap over 60 KiB is refused before it is queued (`chat.error.tooLarge`, FR-012). Group
snapshots are split (R9); a group picture travels as a thumbnail of ≤ 12 KiB (base64 ≤ 16 KiB).

**Rationale**: common Nostr-Relays accept 64 KiB events (strfry's default `maxEventSize` is 65,536;
others accept more). Presence's 16 KiB would leave ~8 KiB of rumor: too little for 4,000 non-ASCII
characters plus a card.

**Alternatives considered**: 16 KiB like presence (too small); splitting long texts over several
wraps (reassembly, partial delivery states; long texts can go as a file instead, edge case in spec).

**Amended 2026-12-22**: the wrap limit is 32 KiB and the ratchet plaintext 10 KiB (spec 095 research R5 as amended
that day): one default Nostr-Relay refuses larger gift wraps. What fits is still decided by the trial below.

**Amended 2026-12-23 (operator: "es sind ja auch DATEIanhänge")**: at 10 KiB the attachment list itself may no longer
fit (ten files with 120-character names and a preview of emoji measure 13,752 bytes). A message that does not fit one
wrap therefore goes whole as one file: `message.json` (`application/vnd.haex.chat-message+json`), marked
`"inline": true`, holding the message body `{text, attachments}` with the full text and every file's reference and key.
The message itself carries only the preview and this one file. The sender uploads the files first, tries the wrap with
them, and builds the message file only when it does not fit; its own rows match the receiver's: the message file at
index 0, the files it carries from index 1. The receiver downloads the message file like the text file before, writes
the rows of the carried files and then downloads them as any file. This replaces `message.txt`: a long text alone goes
the same way, with no attachments in the file. A file name is bounded by nothing but the operating system. The receiver
honours the marker only for the sole attachment of a message, of that mime type, ≤ 8 MiB (a text at 1,000,000
characters, every one JSON-escaped to six bytes, fits), and reads the file as damaged when it is over the bounds of a
message or carries a message file itself. The message file takes nothing of the limit of the message's files. No older format is read (there are no users yet). The receiver downloads the
message file automatically even above a smaller download limit, so the text and the file list arrive; the setting
"never" holds it back too.

**Amended 2026-11-20 (operator, [design](../../docs/plans/2026-11-20-long-messages-design.md))**: 4,000
characters turned out far too few. The text limit is no longer a constant but the real size: the send
command builds the envelope with the own card and a trial wrap; what fits (rumor ≤ 24 KiB, ratchet
plaintext ≤ 20 KiB, spec 095) goes inline as before, with no character limit. Anything else goes as
the file `message.txt` over the Blossom path of US3, marked `"inline": true`, with a preview of the
first ~1,000 characters (cut at a word boundary) as `text`; the receiver downloads it automatically
(≈ 400 KB, below the 25 MB limit) and the window shows it in full, collapsed with "Weiterlesen"
(FR-012a). The upper bound is 1,000,000 characters (< 4 MB, below the 4 MB the receiver honours for
the marker). A receiver honours the marker only for `text/plain` and ≤ 4 MB. _Changed 2026-11-25:_ notes
(FR-002b) are sent like messages, so the same rule applies to them. Splitting over several wraps stays rejected.

## R3 One Nostr client per vault session for the chat

**Decision**: A new `chat::delivery` service owns its own `nostr_sdk::Client`, started and stopped with
the vault session from the same hooks as sync (`instances/open.rs:149-174`, `create.rs`, `import.rs`),
under the vault gate's tracker and cancel token. It:

- connects to the vault's effective Nostr-Relays (`ServerConfig::effective_nostr_relays`,
  servers.rs:91) and the stored contacts' Nostr-Relays for receiving; listening to contacts' relays
  makes the fallback to a sender's own relays work when the recipient card names none, and card
  changes update subscriptions on catch-up;
- subscribes `{"kinds":[1059],"#p":[own device key]}` with `since` = last seen `created_at` − 48 h
  per relay (kept in `chat_relay_cursors_no_sync`);
- publishes to a contact's Nostr-Relays (from `contacts::card::received::addresses`, received.rs:180,
  or from a group member's stored card) with `send_event_to`;
- reacts to `wakeups.relays` / `network` (spec 043 app resume) by reconnecting and resubscribing;
  the waiting outbox rows are tried again at once;
- reads the client's notifications in a task of its own that hands wraps on through an unbounded
  queue, because nostr-sdk silently skips notifications for a reader that falls behind (found by the
  soak test of PR C1), and fetches the stored wraps since the cursor again every 10 minutes as a net
  under events a Nostr-Relay dropped (`ponytail:` fixed interval);
- treats a Nostr-Relay's rate limit (e.g. 60 events a minute per connection) like any refusal: the
  outbox backs off and tries again.

**Rationale**: presence's client calls `unsubscribe_all()` on every refresh (presence_loop.rs:221-226)
and would kill the chat subscription; link host and join also run their own clients
(link/host_task.rs:368). A separate client is the existing pattern. Nostr-Relay changes apply on the
next vault open, as for presence (sync/commands.rs:450-483).

**Alternatives considered**: sharing presence's client (needs a subscription-id discipline across
modules and couples two lifecycles); a client per contact (connection count grows with contacts).

## R4 Deduplication, own devices and ordering

**Decision**:

- Every chat event carries a random 128-bit `id`. A message row's primary key is
  `UUIDv5(CHAT_NS, conversation id ‖ sender vault ‖ id)`; the receiver checks-then-inserts (no UNIQUE on
  CRDT tables, migrations_contacts.rs:6-10). The same message reaching a device by two Nostr-Relays, as
  wraps to two own devices, or by own-device sync lands on the same row (FR-015).
- Seen gift wrap ids are kept 30 days in `chat_wraps_seen_no_sync` so a wrap is decrypted once.
- The sender wraps every event to its **own other devices** too (device list of the own vault), and every
  sender wraps to every device on the recipients' cards, so all own devices receive everything even if
  they are never online together (FR-016). Own-device CRDT sync carries the same rows as well; both paths
  converge on the same primary keys.
- Order: `sort_at = min(sent_at, received_at + 5 min)` (FR-021, edge case "wrong clock"), ties by id.

**Rationale**: derived ids are the project's way to get uniqueness under CRDT (contacts::ids,
extensions::ids). Per-column LWW (haex-crdt row.rs) merges identical inserts without conflict.

**Alternatives considered**: relying only on own-device sync (fails when own devices are never online
together, US2 scenario 6); a UNIQUE index on message ids (halts sync on conflict).

## R5 Sender verification and the carried card

**Decision**: Every rumor carries the sender's **current signed vault address** (`haex:card:` text,
~0.5–2 KiB). The receiver:

1. unwraps; drops if the wrap id was seen;
2. decodes and verifies the card (vault identity signature, contacts/card);
3. requires the seal's key to be a device on that card, not removed;
4. compares with the stored card of that vault (`received::stored`, received.rs:223): a card older than
   the stored one by `(list_generation, issued_at)` is refused (same threshold as `foreign_trust`,
   foreign_auth.rs:376-408); a newer card of an existing contact replaces the stored one through
   `received::replace` (spec 060 rule, FR-020);
5. drops everything from a blocked vault (`received::is_blocked`, received.rs:307) without receipts
   (FR-042);
6. checks the rumor's `to` (the conversation's member set or group id) includes the own vault.

Group members that are not contacts keep their latest verified card in the member row (R9), not in the
address book.

**Rationale**: always carrying the card keeps every receiver's view of the sender's devices and
Nostr-Relays current without a lookup service; the size fits R2. Reuses the card format and the
generation rule of 060/057 (one implementation).

**Alternatives considered**: carrying only a card hash (needs a fetch path for unknown hashes);
carrying the card only on change (needs per-recipient bookkeeping; the bytes saved do not matter at
chat volumes).

## R6 Delivery states, receipts and the outbox

**Decision**:

- Per recipient vault a `chat_deliveries` row with independent timestamp columns `sent_at`,
  `delivered_at`, `read_at`, `failed_at` + `failed_reason`, `files_at`. The displayed state is derived
  (failed > read > delivered > sent > waiting). Each column is written once, so concurrent writers on
  own devices merge per column without losing a state (haex-crdt per-column LWW).
- _sent_: at least one Nostr-Relay of the recipient answered OK to the publish.
- _delivered_: a receipt rumor (`receipt`, kind 24121) arrived. Only the device that **inserted** the
  message row (not the one that got it by own-device sync) sends the delivery receipt; receipts are
  batched per conversation and sent at most every 2 s. File receipts (`files`) are the exception: every
  device that stored a file confirms it for itself (R13).
- _read_: sent by the device on which the user opened the conversation, only with read receipts on
  (FR-024) and never for an unaccepted request (FR-043).
- The outbox `chat_outbox_no_sync` holds per event: payload, recipients still to do, attempts,
  `next_attempt_at`, last error. Back-off 5 s, 15 s, 1 min, 5 min, then every 15 min; after 24 h without
  any Nostr-Relay accepting, the delivery is _failed_ ("Erneut senden" re-queues). The outbox is
  device-local: the device that wrote the message sends it (`ponytail:` a message queued on a device
  that never comes back stays _waiting_; upgrade: hand-over to another own device via a synced claim).

**Rationale**: timestamp columns turn a monotone state into set-once fields, which per-column LWW merges
correctly; one receiving device per vault keeps receipts from multiplying.

**Alternatives considered**: one `state` column (two devices raising it concurrently may lower it
again); a receipt from every receiving device (N× wraps for no information).

## R7 No direct connection between vaults for the chat

**Decision**: Messages and files travel only through Nostr-Relays and Blossom-Servers (operator,
2026-11-01, spec Clarifications and FR-018). No new iroh protocol, no reachability check, no second
path to test.

**Rationale**: one path for online and offline; every device (recipients' and the sender's own) gets
everything the same way. The cost is that every file passes a Blossom-Server (encrypted) and file size
is bounded by that server (R12).

**Alternatives considered**: direct transfer over a new ALPN `haex-vault-chat/1` when both sides are
online, Blossom otherwise (the first plan draft; rejected by the operator for a single Nostr path);
spec 056's `haex-files/1` (cannot deliver to a contact without a read-write share,
files/peer/serve/check.rs:21-29).

## R8 Files over Nostr-Relays without Blossom

**Decision**: Not done. A file is never split into Nostr events.

**Rationale**: Nostr-Relays take events up to about 64 KiB; a 100 MB file would be ~1,700 events per
recipient device, which Nostr-Relays rate-limit or ban, and no Nostr client does it. Blossom is the
Nostr way for files (BUD-01/02, NIP-B7; nostr 0.45 ships `nips::nipb7`).

## R9 Groups: membership as per-member last-writer-wins over ops

**Decision**:

- A group has a random id; its membership is a set of **member ops** `add`, `remove`, `leave`,
  `accept`, `decline` and **meta ops** `rename`, `picture`, each with `(op_id, at = sender time, by)`.
- Receivers reject an op whose `at` is more than five minutes ahead of their current time; this bounds
  sender-controlled future timestamps while allowing normal clock skew. Every member applies each
  accepted op it receives; per member the op with the greatest `(at, op_id)` wins;
  likewise per meta field. All members receive all ops (ops go to every current member plus the
  affected one), so they converge on the same list (FR-056) independent of arrival order.
- Ops by a vault that is not a current member at `at` are ignored. Any member may add or remove
  (FR-053/FR-054, no admins).
- An invitation (`group.invite`) carries the group id, name, the current member list with each member's
  signed card and state, split into parts so each wrap stays within R2 (≤ 12 cards per part); the
  invitee stores the parts and shows the invitation once all parts arrived (part count in each part).
- Members store `card` (latest verified) per member row; messages from a member are verified against it
  (R5) and update it when newer.
- Messages are only addressed to members in state `member` at send time; a new member never receives
  older messages (FR-051).
- Limit 32 members (FR-052): each message costs Σ devices wraps; 32 members × ~3 devices ≈ 100 wraps per
  message, still small for Nostr-Relays.

**Rationale**: NIP-17 identifies a group by its participant set; renaming or changing members would
create a new chat. Ops with LWW per member are the smallest model that supports add/remove/leave and
converges without a coordinator. One row per member (not a JSON list) is required by per-column LWW
(haex-crdt).

**Alternatives considered**: NIP-29 relay-based groups (a relay is the authority, contradicts
E2E-only Nostr-Relays); MLS / NIP-EE (much larger; ruled out for sync in 2026-09-27 decisions);
participant-set identity (no renames, no stable group).

## R10 Requests and unknown senders

**Decision**: A direct conversation whose other vault has no stored, non-blocked card
(`ContactsService::card_of_vault` → `Unknown`) is created with `state = request`. Group invitations
from anyone are requests until accepted (US4/US5); from a non-contact they show under "Anfragen" without
sound. Accepting a direct request runs spec 060's preview/merge with the carried card
(contacts/share/preview.rs, merge.rs): the window hands the card to the address book's preview
(share inbox), and storing a card of the vault (`received::save`) sets `state = active` for its
requests, whichever route stored it and on whichever own device (revision 2026-11-02, PR D). Declining deletes the conversation
locally (sender gets a delivery receipt only, never _read_). A later message from the same vault creates
a new request.

**Rationale**: reuses 060's import path (one implementation) and 051's "Von Unbekannten" idea.

## R11 File encryption for Blossom

**Decision**: Per file a random 256-bit key. The file is encrypted in **1 MiB segments with
AES-256-GCM** (`aes-gcm` 0.11, Cargo.toml:184), nonce = 8 random bytes ‖ 32-bit segment counter, the
last segment flagged in the AAD (STREAM construction against truncation and reordering). Format header
`HXCF` v1 + segment size. Blossom addresses the blob by SHA-256 of the ciphertext; the rumor carries
key, ciphertext hash, plaintext SHA-256, size, MIME type and name. The receiver checks both hashes
(FR-032). Segmenting keeps memory bounded on Android for large files.

**Alternatives considered**: NIP-17 kind 15's single AES-GCM (whole file in memory, 100 MB on phones);
ChaCha20-Poly1305 (equally fine; AES-GCM matches NIP-17's choice and spec 048 already uses it).

## R12 Blossom protocol and keys

**Decision**: BUD-01/02: `PUT /upload` (body = ciphertext, header `Authorization: Nostr <base64 event>`
with a kind 24242 event, tags `t=upload`, `x=<sha256>`, `expiration`), `GET /<sha256>`,
`DELETE /<sha256>` (kind 24242 `t=delete`). `HEAD /upload` (BUD-06) first to learn size limits and
refusals. Each upload is signed with a **fresh key per blob**; its secret is kept in
`chat_blobs_no_sync` on the uploading device so that device can delete the blob later (BUD-02 ties
deletion to the uploader's key). Downloads need no auth.

Servers that only accept registered keys: the user may create a **Blossom upload key** in the chat
settings; it is stored as an entry of the password manager (tag `haex-blossom`, spec 052 pattern) and
its npub is shown to register at the server. With such a key, uploads use it instead of a fresh key.
This is how US8 scenario 2 ("credentials from or into the password manager") is met: Blossom has no
passwords, its credential is a key.

**Size limits and public servers** (checked 2026-11-01): Blossom itself has no size limit; each server
sets its own and reports it on `HEAD /upload` (BUD-06). nostr.build's Blossom server (blossom.band /
blossom.nostr.build) states "a hard cap of 100 MiB per upload (20 MiB for free uploads)" and that free
uploads accept images, audio and video only; the other servers probed (blossom.primal.net,
nostr.download, cdn.nostrcheck.me) require a signed auth event even for `HEAD /upload`, so their limits
could not be read without a key. Many public Blossom-Servers are media hosts for Nostr posts and may
refuse opaque encrypted blobs (`application/octet-stream`).

Consequences:

- Before every upload HaexVault sends `HEAD /upload` (with auth) and shows the server's refusal or limit
  before the message is sent (FR-034: 200 MiB is HaexVault's own cap; a lower server limit wins).
- A server enters the preset list only after a test (implementation task) shows it accepts an
  encrypted 20 MB blob anonymously, reports limits and honours `DELETE`. If no public server passes,
  the default is "Keiner" and the settings explain the choice (FR-038); the presets live in code next
  to the default Nostr-Relays (servers.rs:35-39) and are reviewed when they change.
- Paid plans work with the Blossom upload key above (registered npub).
- A self-hosted Blossom-Server (open-source implementations exist, some store into S3) is entered as an
  own address; documenting a recommended setup is out of scope.

HTTP uses `reqwest` 0.13 with `rustls` and `stream` (Cargo.toml:247) through the pinned client
(remote_storage/http.rs:19, no redirects, no proxy); upload streams the segments
(`Body::wrap_stream`, as webdav/upload.rs:84).

**Alternatives considered**: device key for uploads (links all uploads of a device for the server);
one vault-wide upload key always (same linking; kept only as opt-in for servers that need it); own S3
from spec 038 (operator chose Blossom).

## R13 Blob lifetime

**Decision**: Every device that stores a file sends a receipt with `files` (the attachment index) for
**that device**. The uploading device keeps in `chat_blobs_no_sync` the set of device keys still expected
(every device on every recipient's card at send time plus the sender's own other devices). When all have
confirmed, it `DELETE`s the blob. A sweep on vault open and every 6 h deletes blobs older than 30 days
(FR-035). Devices that get `404` show "Datei nicht mehr verfügbar". A device added to a vault after the
blob was deleted has no way to get the file (spec FR-033).

`ponytail:` a recipient device that is never opened again keeps the blob until the 30-day sweep;
upgrade: delete earlier when the recipient's newer card no longer lists that device.

**Alternatives considered**: delete after one device per recipient vault confirmed and let other own
devices fetch from it (needs a direct device-to-device path, ruled out in R7).

## R14 Storing chat files on the device

**Decision**: Received and sent files are kept in a vault-owned encrypted folder (spec 048) per
device, modelled on `agent_browser::profile_store::ProfileStore` (profile_store.rs:30-121):
`<app_local_data>/chat-files/<vault instance>/` holds an encrypted folder `Chat`, created if missing;
files are written under their attachment id, which is unique, so equal names never clash (PR E2a: no folder per conversation). Whether this
device holds a file, and the state of its download, is device-local (`chat_attachment_files_no_sync`).

`files::encrypted::transfer::put_file` seals a whole file in memory (transfer.rs:256).

**Amendment (2026-11-21, files up to 200 MiB, FR-034)**: the `ponytail:` of this section is paid. Chat files
go through a streaming put in `files::encrypted` (a sibling of `put_file` that takes the plaintext
in pushes, seals it with `SealedParts` and writes the sidecar only when the caller says the check
passed), so a transfer holds a few segments, not the file. A semaphore of 1 guards first-time
folder creation; it does not serialize writes or cap concurrent transfers. Sending reads the source
three times: measurement, upload, and this device's own copy. The source must remain reopenable
through the third read; a changed upload fails with `chat.file.changed` and the message is not
queued. Receiving writes into the store while it downloads and drops the content object if a hash
fails.
Upload and download time out after 30 s without progress and after `5 min + size / 64 KiB/s` in
total, not after a flat 5 min. Design: `docs/plans/2026-11-21-large-files-design.md`.

"Öffnen" goes through the files viewer (`files_open` → `Opened`, browser_commands/view.rs:58-80;
`Viewer.vue`, `PdfViewer.vue`, `MediaViewer.vue`) with a chat source; "Mit System-App öffnen" through
`files_open_system` (view.rs:306, desktop only; on Android the action is hidden, as today).
"Speichern unter" uses `pickSaveTargetAsync` (src/composables/usePickedFile.ts) and Rust writes through
`tauri_plugin_fs` (files/picked.rs), which handles Android `content://` targets.

**Alternatives considered**: CRDT BLOBs like password attachments (passwords/binaries.rs; syncs every
file to every own device, 25 MiB limit; too heavy for 100 MB files); plain files in the download folder
(unencrypted at rest; violates the encrypted-storage rule).

## R15 Data model: extend `chat_threads`, new tables for contact messages

**Decision**: `chat_threads` stays the one list of conversations and gets `kind` (`agent` default,
`direct`, `group`), `state`, `peer_vault`, `muted`, `last_read_at`, `picture`. Contact messages go into a
**new** table `chat_peer_messages` instead of `chat_messages`: agent messages keep their LLM roles and
validation (storage/chat_messages.rs:112-151), and spec 068 can change them without touching contact
messages. Details in [data-model.md](./data-model.md). Migration `0049_chat_contacts`;
`HAEX_TRIGGER_VERSION` 30 → 31 (new CRDT tables and columns, migrations.rs:121).

**Alternatives considered**: one message table with nullable sender and LLM columns (role validation
and 068 rework would entangle both kinds); a separate conversation table (two lists to merge, two
navigation paths, the agent list's CRUD duplicated).

## R16 Agent access

**Decision**:

- New `AgentFileKind::ContactChats` in `agent_file_permissions` (files/permissions.rs:28-36), targets `*`
  or `thread:<id>`; asked through `PermissionPrompt` with a new `ask_contact_chats` (pattern of
  `ask_contacts`, files/agent/prompt.rs), "Einmal erlauben" / "Immer erlauben" / "Ablehnen"; a refusal is
  mapped to "not found" (pattern `contacts::agent::hidden`, agent.rs:92).
- Native executor `chat::agent_actions` (pattern contacts/agent_actions.rs) with actions
  `chat.contacts.conversations.list`, `chat.contacts.messages.read` (serves external agents), and
  `chat.contacts.message.send` with `confirming_action_ids` + mandatory dialog (pattern
  contacts/agent_share.rs + agent_share_confirm.rs: event, 120 s timeout, answer command); the dialog
  shows text, attachments and recipients.
- MCP: data scope `chat.contacts.read` in mcp_server/grants.rs:294-327; send stays `confirmsItself`
  (mcp_server/dispatch.rs:236-243).
- Agents never get group, request, block or settings actions (FR-072): none are agent-callable.

**Rationale**: the same three-part pattern (grant table, prompt, confirm executor) already guards
contacts and passwords; reusing it keeps one permission UI (AgentPermissionDialog.vue).

## R17 Notifications

**Decision**: `chat::notify` shows a system notification through `tauri-plugin-notification` (Cargo.toml:347,
patched for desktop clicks) for a new message in a conversation that is not muted and not open in a
focused window, while the vault is open (FR-023). Tap routes to the chat app with the conversation, via
the same `on_action` mechanism as extensions/desktop.rs:65-95, generalised into a shared
`notifications` module with a typed target instead of a second registry. Requests: title only ("Neue
Anfrage"), no text. Android: permission requested on first use (desktop.rs:135-152 pattern).

## R18 Frontend structure

**Decision**:

- `ChatApp.vue` (493 lines) keeps the agent conversation, whose state the tab actions share
  (`useChatTab`); its model wiring moves into `useAgentModelState.ts` to stay below 500 lines
  (PR B). A contact or group conversation renders `chat/PeerConversation.vue` instead of the agent
  section (message list, composer without agent controls, members panel for groups).
- `ThreadSidebar.vue` becomes the conversation list; peer rows in `PeerListItem.vue` with avatars
  (`ContactsAvatar`), unread badge (`ShadcnBadge`); "Anfragen" entry. _Revised 2026-11-01 (PR B2):_ no
  kind filter; the agent is one entry (`AgentListItem.vue`) whose sessions are reached through
  `AgentHeader.vue` ("Neue Sitzung") and `AgentSessionsPopover.vue` ("Verlauf"). The routes stay:
  `thread/:id` still names the open agent session, so tab history and actions keep working. No
  backend change for it: the "Agent" entry takes time and title from the newest row of `list_threads`
  (already ordered by `updated_at`). The "Ich" entry is a conversation of kind `note` with an id
  derived from the own vault: notes are `chat_peer_messages` rows without delivery rows. _Changed
  2026-11-25 (operator: a note must reach an own device although the sender went offline):_ a note
  also gets an outbox row for the own other devices, so the delivery service publishes it as a gift
  wrap (`to: { "note": <own vault> }`) and the CRDT sync stays a second way to the same row.
- Routes (appRoutes.ts:277-285): keep `''` and `thread/:id` for agent conversations, add
  `contact/:id` for contact and group conversations (it opens on top of the agent conversation,
  which keeps running) and `requests`.
- New: `NewConversationDialog.vue` (agent / contact / group), `PeerMessageList.vue`,
  `AttachmentBubble.vue`, `ContactCardBubble.vue`, `GroupMembersPanel.vue`, `RequestBanner.vue`,
  `SendConfirmDialog.vue` (agent send, mounted beside ShareConfirmDialog in
  `src/pages/workspace/[instance].vue`).
- Address book `EntryPage.vue`: "Nachricht senden" next to "Teilen" when `contact.card` exists and not
  `isSelf`. `ShareDialog.vue`: target "Im Chat senden" with a conversation picker; the attachment is
  the 060 share output plus the photo (FR-060).
- Settings: category `chat` in `src/lib/settings/registry.ts`, view `settings/ChatView.vue`;
  `scripts/check-settings.ts:119` expects seven categories.
- Actions in `src/lib/actions/chatActions.ts` get `chat.contacts.*` (agent-callable per R16) and UI
  actions for groups/requests (not agent-callable); i18n de/en; literal `lucide:*` icon names
  (nuxt.config.ts:79-88 icon scan).

## R19 Test rigs

**Decision**:

- Rust integration tests with `MockRelay` (nostr-sdk `local-relay`, Cargo.toml:436) and a test
  Blossom server on `hyper` (already a dev-dependency, Cargo.toml:458) in
  `src-tauri/tests/support/blossom.rs` (in memory: PUT/GET/HEAD/DELETE, auth check, size limit).
- Multi-vault test support like `extensions/peers/test_support.rs`: two and three vaults with cards
  exchanged, one with two devices.
- E2E (spec 016/033 rig): `e2e_nostr_relay` exists; a new `src/bin/e2e_blossom.rs` behind the `e2e`
  feature using `hyper` as an optional dependency (no new crate). Scenarios in quickstart.md.
- Only the relevant test targets are built (memory: full builds crashed VS Code).

## R20 Relationship to spec 068 and ordering

**Decision**: 068 has no code yet (0/52 tasks). This spec keeps the agent UI in
`ChatApp.vue` (model wiring in `useAgentModelState.ts`) and adds `kind` to `chat_threads` with default `agent`; 068's later changes to the
turn engine and agent UI land in those places. Nothing here touches `chat/turn/`, `ChatState` or
`model_jobs`.

## R21 Graph check (constitution "graphify first")

Queried for: gift wrap, presence wrap, nostr client, foreign auth, peer protocol, encrypted folder
store, attachment viewer, agent permission prompt, confirm dialog, notification, chat thread,
conversation, delivery receipt, outbox, blossom. Reused: `presence::wrap_payload`/`unwrap_rumor`,
`DeviceKeys`, `ServerConfig::effective_nostr_relays`, `received::{stored, addresses, replace, is_blocked}`,
`ProfileStore` pattern, `files_open`/`files_open_system`,
`PermissionPrompt`, `agent_share_confirm` pattern, `extensions::desktop` notification routing,
`preferences` accessors, `vault-data-changed`. No existing outbox, receipt, Blossom or group-membership
code exists; these are new. No iroh protocol is added (R7).

## R22 Message queue and injection into the running turn (US9, 2026-11-28)

**Decision** (operator 2026-11-28): while the agent answers, Enter queues a message and Ctrl+Enter, or
the "Jetzt senden" button of a queued chip, injects it before the model's next call; Shift+Enter stays
the line break. The queue is per conversation: chips show only where they were typed. A stop only
interrupts the running turn of its conversation and leaves the queue alone, so the chips go out
afterwards in order; a turn that fails returns the texts and attachments to the input field; closing the
app (and locking the vault) discards everything. This amends R20: PR Q touches `chat/turn/` and
`ChatState`, in three places only: an inbox in `ChatState`, the injection point after a stored tool
round, and the `latest_from` boundary of `fit.rs`.

**What the code does today** (read 2026-11-28): the composer blocks sending while `busy`
(`sendDisabled` in `useAgentModelState.ts`); `send_message` waits up to `SEND_WAIT_WHEN_BUSY` (10 s)
for a chat held by a model load or a spoken round, then fails. `start_turn` takes the chat's one
operation lock and `TurnRunner::run` loops `run_step` → `tool_round` until a step asks for no tools;
a tool round persists its rows, appends them to the request, runs `fit::fit`, and returns
`Continue`. Nothing reads input between rounds. In the window, `input`, `attachments`, `busy`,
`turnSetupPending` and the streaming refs are single refs shared by all conversations; the stop
button shows for any running turn.

**Why the injection point is after the stored round**: the message then has a well-defined place (after
the tool results, before the next call), the request is consistent (every tool call has its result),
and nothing running is cancelled. A turn whose last step asked for no tools has no later call; the
message then has to be the next turn (FR-097).

**Why queue entries stay in the window**: the operator wants them gone on closing the app (FR-103),
so storing them (vault, CRDT, disk) would only add something to delete. The send of an entry is the
existing `send_message`, with its idempotency, model checks and attachment reading; the queue adds no
second send path. Injected entries are the exception: the host needs them in memory (the inbox) and
persists the user row at the moment it takes them.

**Per conversation, concurrent turns are 068's**: the operator wants several conversations to run
turns at the same time; that is spec 068 R1 (`TurnSlots`, `operation` as RwLock, T009) with the window
side in T015, and none of it exists yet (no `TurnSlot` in `src-tauri`, checked 2026-11-28). The queue
therefore says only this: each conversation has its own queue and it drains when that conversation's
own turn ends; the inbox is per running turn (a map keyed by thread id now, a `TurnSlot` field later; built as a `TurnSlot` field, see the note in tasks.md),
so nothing in PR Q has to change when slots arrive except where the inbox is stored. With today's
single `operation` Mutex a send in another conversation while a turn runs elsewhere waits up to
`SEND_WAIT_WHEN_BUSY` or fails, as it does now, and the window's global `busy` still blocks it; a
conversation's entries wait for the lock if something else holds it after its own turn ended. PR Q
needs neither T009 nor T015 and can ship first. A rule across conversations (typed-time order) was
considered and dropped: it rests on the single lock.

**Return after an error** (FR-107): the input field is shared, so the returned texts go into it only
when their conversation is open; otherwise they wait with the conversation. Texts first in typed
order with blank lines, an existing draft last, attachments attached again once each.

**Stop** (operator 2026-11-28, reversing the first answer): a stop is not an end of the queue, it only
interrupts the running turn (`abort_turn`: cancel token, pending approvals dropped, rows of an
interrupted round not stored, finish reason cancelled). The queue is window state and the cancelled
turn still emits `chat-turn-complete`, so the drain is the same as after a normal finish. The races:
an entry still in the inbox is handed back unstored when the turn ends, so it is a plain chip again;
an entry the runner already took is stored and reported inside the turn task, and a stop reaches that
task only through the cancel token, so taking and storing cannot be split; an injected row whose turn
is stopped before its answer stays in the history and is read by the next turn, which is the same
state a normal turn would leave, minus the answer.

**Rejected**: (1) abort-and-restart as "immediately": throws away running tool work and answer text;
the operator chose injection. (2) Persisting the queue as rows: sync and cleanup for something that
must not outlive the window. (3) Injecting in the middle of a streaming step: the adapters stream one
response per request; a change of the request during it is not possible. (4) Discarding chips on a
stop: the operator wants a stop to interrupt the turn only.

**Risks**: (a) some chat templates and wire formats may not accept a user message directly after tool
results: tested per adapter in T165, and such an adapter is reported as not injectable (T166). (b)
`fit.rs` takes the last non-tool-result message as the start of the latest round: without T161 an
injected message would make the results the model has not seen count as old (see `latest_from`).
(c) The first-step tool offer is not repeated for the injected message (assumption in the spec). (d)
The drain can send into a conversation that is not open (its turn ended while another is open), which
loads that conversation's session model; for a large local model that is a visible delay the person did not trigger at that moment
(T168 checks the window's send for this). (e) The window's single `busy` and streaming refs were
written for one visible turn; T168 must not break the open conversation's view when an entry runs in
another.
