# Contract: Tauri commands

Extends spec 024's `contracts/tauri-commands.md` (server settings). Types are exported to `src/types/bindings/` with
`ts-rs`, as the existing ones.

## Unchanged

- `sync_servers_defaults() -> SyncServers`
- `sync_servers_get() -> SyncServers`
- `sync_servers_set(args: SyncServers) -> ()`: the same input and validation. It now also records the grace period
  (when the change removes or switches off a relay) in the same transaction as the lists, and wakes the follower
  instead of calling `apply_relays` itself. A failure to apply a relay change is logged, never returned (spec 024).

`SyncServers` does not change, because it is also the input of `sync_servers_set`; the grace period is read through its
own command.

## New: `sync_servers_grace_get`

```text
sync_servers_grace_get() -> ServersGrace | null
```

```ts
type ServersGrace = {
  endsAtMs: number // when the grace period ends by date
  nostrRelays: string[] // phased-out Nostr-Relays: kept for the grace period, not in the person's list any more
  irohRelays: string[] // the same for iroh-Relays
}
```

`null` when no record is live. The two lists are the record's lists minus the effective set (data-model.md,
"Phased-out relays"). Never empty both at once.

## New: `sync_servers_end_grace`

```text
sync_servers_end_grace(kind: "nostr" | "iroh", url: string) -> ()
```

Ends the grace period of one relay: removes it from the record, wakes the follower, which applies the new relay set on
this device before the command's work is done being visible (the follower runs once per wake; the command waits for
that run, so "ends at once on this device" holds).

Errors (`HaexError::InvalidInput`, shown as a toast): the relay is not phased out (`"this server is not being phased
out"`); no vault open. Ending a relay that was already ended by another device is the same error, since the record
changed under the caller.

## Events

None new. A change of the preferences reaches the frontend through the existing `vault-data-changed` /
`onVaultTablesChanged(['preferences'])`, which `SyncServersGroup.vue` already uses.

## Command registration

Both new commands are added to the Tauri handler list next to `sync_servers_set`, and to the TS wrappers in
`useSync()` (`syncServersGraceGetAsync`, `syncServersEndGraceAsync`).
