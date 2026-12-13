# Contract: link trust message

`LinkMessage::Trust` and `LinkMessage::TrustChunk`, appended to `sync/link/wire.rs` after `ResumeAccept` so earlier
variant indices stay.

```text
Trust {
    vault_pubkey: [u8; 32],      // the vault's x-only identity key
    lists: Vec<StoredList>,      // every valid device list the host holds: hash, generation, payload, signature
}

TrustChunk {
    vault_pubkey: [u8; 32], // repeated on every chunk so identity cannot change mid-history
    bytes: Vec<u8>,         // sequential slice of postcard(Vec<StoredList>)
    complete: bool,         // true only on the last chunk
}
```

## Order

- **First link**: Hello → Proof → HostProof → Decision{accepted} → **Trust** or TrustChunk* → Plan → Pages … → Transfer → Done.
- **Resume**: ResumeHello → ResumeAccept → **Trust** or TrustChunk* → Pages … → Transfer → Done.

## Joiner

1. Check every list with `StoredList::check(vault_pubkey)`. No valid list: abort the link with `Abort(Incompatible)`.
2. Load the signers of the effective list into the provider before the first page.
3. In `store`, refuse the link if the vault public key the snapshot holds differs from `vault_pubkey`.

The host sends `Trust` when the complete frame fits `FRAME_LIMIT`; otherwise it sends sequential 64 KiB `TrustChunk`
messages and marks the last one complete. The joiner assembles and validates the entire history before installing
signers or accepting snapshot pages. The history may add up to 64 MiB at most: the host refuses to send more, and the
joiner ends the link as soon as the chunks received so far exceed it. The `Transfer` list that names the joiner follows as today. Trust writes are
cancelled with their link attempt.
