# Contract: share card in a chat message

Extends `specs/072-unified-chat/contracts/nostr-chat.md`, `type: "message"`. The envelope version stays 1.

```json
{
  "type": "message",
  "body": {
    "text": "Dateifreigabe: Urlaub.mp4 (8,0 GB)\nZum Öffnen wird eine neuere Version von HaexVault gebraucht.",
    "fileShares": [
      {
        "share": "3f0c…-uuid",
        "device": "<endpoint id, 64 hex>",
        "name": "Urlaub.mp4",
        "mime": "video/mp4",
        "size": 8589934592
      }
    ]
  }
}
```

- `fileShares` is left out when empty. At most 10, counted together with `attachments`.
- `text` is written by the sender's app in the sender's language, and only for builds that do not know `fileShares`. A
  build that knows it does not show `text` when at least one reference is valid.
- The first line of `text` names the files. It also stands for the message in the conversation list and in a
  notification; the second line is the hint for older builds.
- The reference grants nothing. It names no vault: the share belongs to the vault that signed the message.
- `size` and `name` are the sender's word and only for display.
