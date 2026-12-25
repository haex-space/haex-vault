# Contract: Tauri commands and events

## `chat_peer_share_files` (action `chat.peer.shareFiles`)

```ts
{ threadId: string; paths: string[]; idempotencyKey: string } → { messageId: string }
```

Shares every path of this device with the vault of the direct conversation at level `read` and queues one message with a
card each (R3). An existing share gains the access right; an existing right of this vault keeps its level.

Refused before anything is written: not a direct conversation, a path that is no regular file, that this device cannot
serve, that is shared as a folder, or that lies in HaexVault's own data (`chat.share.ownData`), no stored card for the vault (`chat.share.noCard`), none or more than 10 paths. Agents cannot call it: sharing
by agents goes through spec 056 FR-045 only.

## `chat_share_resolve`

```ts
{ attachmentId: string } →
  | { state: 'ready'; storageId: string; path: string }
  | { state: 'unreachable' | 'notShared' | 'noContact' }
```

Dials the device the card names, so the window calls it only on the person's action (FR-008).

## `file_share_end` (action `chat.peer.endShare`)

```ts
{ shareId: string; vaultPubkey: string } → nothing
```

Ends the access of one vault to a file share and, on the serving device, deletes the share when no access right is
left, in one transaction (R10). A share that is already gone is no failure. Agents use `files.shares.revoke` and `files.shares.delete`.

## `ChatPeerMessage.shares`

```ts
{
  id: string
  shareId: string
  name: string | null
  mime: string | null
  size: number
  active: boolean | null
  ending: boolean
}
;[]
```

The message keeps its fallback `text`; a window that shows the cards leaves it out. `active` is set on own messages only: whether the conversation's vault still has the access right. `ending` says that it was taken away on another own device and the serving device does not know yet.

## `TransferEvent`

New: `{ kind: 'waiting', waiting: boolean }`. While true, the transfer waits for the other device (R6).

New: `{ kind: 'restarted' }`. The source cannot continue safely, so the file started again from zero (FR-013).

`Failed` with code `conflict` after a break means that the file has changed.

## Interrupted copies

| Command                      | Arguments                          | Answer              |
| ---------------------------- | ---------------------------------- | ------------------- |
| `files_interrupted_list`     | none                               | `InterruptedCopy[]` |
| `files_interrupted_continue` | `id`, a channel of `TransferEvent` | the transfer's id   |
| `files_interrupted_discard`  | `id`                               | nothing             |

```ts
type InterruptedCopy = {
  id: string
  sourceId: string
  name: string
  bytesDone: number
  bytesTotal: number
}
```

A copy that is running in this session is not listed.
