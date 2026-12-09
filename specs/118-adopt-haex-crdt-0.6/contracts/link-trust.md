# Contract: link trust message

`LinkMessage::Trust`, appended to `sync/link/wire.rs` after `ResumeAccept` so earlier variant indices stay.

```text
Trust {
    vault_pubkey: [u8; 32],      // the vault's x-only identity key
    lists: Vec<StoredList>,      // every valid device list the host holds: hash, generation, payload, signature
}
```

## Order

- **First link**: Hello → Proof → HostProof → Decision{accepted} → **Trust** → Plan → Pages … → Transfer → Done.
- **Resume**: ResumeHello → ResumeAccept → **Trust** → Pages … → Transfer → Done.

## Joiner

1. Check every list with `StoredList::check(vault_pubkey)`. No valid list: abort the link with `Abort(Incompatible)`.
2. Load the signers of the effective list into the provider before the first page.
3. In `store`, refuse the link if the vault public key the snapshot holds differs from `vault_pubkey`.

The host sends the lists it holds when it serves the snapshot; the `Transfer` list that names the joiner follows as
today.
