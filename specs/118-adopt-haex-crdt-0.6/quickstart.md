# Quickstart: validate the move to haex-crdt 0.6

## Before updating real vaults

Sync every device of each vault once with the old build, so that no device misses a delete (research R4). Keep a copy
of each vault folder.

## Automated checks

```bash
nix develop --command cargo fmt --manifest-path src-tauri/Cargo.toml --check
nix develop --command cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
nix develop --command cargo test --manifest-path src-tauri/Cargo.toml
```

Expected: all green, including

- the migration tests of `0077_single_column_keys` (every row and value of the seven tables survives, ids equal on two
  stores, `UNIQUE` on the old key);
- the old-vault fixture `tests/pre_rename_vault.rs` opening under 0.6.1;
- two-store sync tests: concurrent writes of one preference converge, nothing held (SC-002);
- the former park tests, now against the crate's holds (SC-004);
- signature tests: a forged, stripped or foreign change is refused and logged, the rest of its batch applies; a removed
  device's change after its limit is refused, including when another active device vouches for it (SC-003, FR-020);
- a link test in which the joiner verifies every snapshot page and nothing is held at the end.

## Manual check on the operator's devices

1. Update one device, open a vault: it opens, every preference, password entry and phone sync state is there.
2. The diagnostic log shows no `haex-security` line.
3. Update a second device and sync: the first sync ships the whole vault once (expected), then both converge.
4. Change the same vault-wide preference on both devices offline, then sync: both show the newer value.
5. Link a new device: the first sync completes without waiting.
6. After the repair release has run, link a second new device to a vault whose contacts or chats were written by a
   device that was not updated yet: the first sync completes, the new device shows the same valid contacts and chats,
   and the log has no `haex-security` line solely because signer and author differ (US4, research R12).
