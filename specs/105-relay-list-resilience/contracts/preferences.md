# Contract: vault preferences added by spec 105

Both records are vault-scope preferences (`PrefScope::Vault`), synced like `sync.servers.*`. They are read and written
only through `storage::preferences` inside `servers_grace.rs`. The three existing list keys keep their shape
([data-model.md](../data-model.md)).

## `sync.servers.grace`

Absent: no grace period. Otherwise a JSON object:

```json
{
  "startedMs": 1764590000000,
  "endsMs": 1767182000000,
  "nostr": ["wss://relay.damus.io", "wss://nos.lol"],
  "iroh": ["https://euw1-1.relay.n0.iroh.iroh.link"]
}
```

| Field       | Rule                                                                   |
| ----------- | ---------------------------------------------------------------------- |
| `startedMs` | Unix ms; the change that removed a relay                               |
| `endsMs`    | `startedMs` + 30 days (`GRACE_PERIOD` in `servers_grace.rs`)           |
| `nostr`     | the Nostr-Relays in use before the change; empty when none was removed |
| `iroh`      | the iroh-Relays in use before the change; empty when none was removed  |

Readers: unparseable or missing fields read as "no grace period" and are logged once, as the list keys do. Entries that
are not valid URLs of their kind are dropped (`is_nostr_relay`, `is_iroh_relay`). At most 20 entries per list on write (the old list plus a merged earlier record).

Writers: `sync_servers_set` (creates or merges), `sync_servers_end_grace` (removes one relay), the follower (clears an
ended record: expired, all applied, or no phased-out relay left). Concurrent writers resolve last-writer-wins; the
consequence is a shorter or longer grace period, never a lost list.

## `sync.servers.applied.<device>`

`<device>` is the device public key (32 bytes) in lowercase hex. Value: a 64-character lowercase hex string, the config
hash below. The key name passes `preferences::validate_key` (length and charset checked in the task that adds it).

Writer: only the device the key names, after the follower applied the plan for the lists it read, and only when the
value differs from the stored one. Reader: every device, to decide whether every other listed device applied.

A removed device's marker is ignored when deciding and is not deleted by this feature.

## Config hash

```text
hash = lowercase_hex( SHA-256(
    "haex/sync-servers/v1" ||
    0x00 || join("\n", sorted_unique(nostr_relays))  ||
    0x00 || join("\n", sorted_unique(iroh_relays))   ||
    0x00 || join("\n", sorted_unique(disabled))
) )
```

The inputs are the three stored lists of `ServerConfig`, not the effective lists, so switching a built-in server on or
off changes the hash. Sorting makes the order of entries irrelevant. A unit test pins one fixed vector so a refactor
cannot change the value silently: devices of different app versions compare these hashes.

## Compatibility

A device without this feature neither writes nor reads these keys and ignores them if it receives them (unknown vault
preferences are kept as they are). The grace period then ends by date, not by marker (research R5).
