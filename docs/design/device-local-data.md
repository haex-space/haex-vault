# Device-local data

What stays on one device and never syncs: tables whose name ends in `_no_sync` ([ADR 0001](../adr/0001-device-scoped-data-convention.md)) and
folders next to the vault. The page "Daten auf diesem Gerät" lists them by kind and lets a person
delete what is safe to delete. Behaviour: `specs/112-device-local-data/`. Code: `src-tauri/src/local_data/`.

## Add a table that stays on the device

1. Add the table to `TABLES` in `src-tauri/src/local_data/registry.rs` with the kind it belongs to.
   If no kind fits, add a line to `KINDS` first. The test
   `every_device_local_table_of_a_migrated_vault_has_a_kind` fails and names the table until you do.
2. Decide the class. The default is **protected**. Make a kind **clearable** only when you can say in one
   plain sentence what a person loses by deleting it, and when the app works without the rows.
3. Add the texts for a new kind under `settings.localData.kinds.<id>` in `en.json` and `de.json`:
   `name`, `purpose`, and `loss` (clearable) or `reason` (protected).
   `pnpm check:local-data` fails when one is missing.

## Add a folder

Add a variant to `LocalFolder` in `src-tauri/src/local_data/folders.rs`. The `match` that gives it a
kind is exhaustive, so a variant without a kind does not compile. What lies in a managed root but in no
variant is shown as "other files" and is protected: nothing unknown is deleted.

## A kind that something else uses while it is deleted

Give the kind an owner (`local_data/owner.rs`): `busy()` says it is in use (a deletion never waits),
`before()` and `after()` stop and restart what uses it, `clear_files()` removes files that a writer
holds open. Owners that need the running app are built in `local_data/commands.rs` (`owner_with_app`).

## Never delete

Device keys, the journals of migrations and the chat's ratchet state are protected. Deleting them
breaks the app or the encryption. Do not move such a kind to clearable to make a list shorter.
