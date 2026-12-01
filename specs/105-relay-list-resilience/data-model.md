# Data Model: relay-list resilience

No migration and no new table. Two kinds of record live in the vault's synced preferences (`PrefScope::Vault`), next to
the three lists that exist already. Shapes and writers are in [contracts/preferences.md](contracts/preferences.md).

## Existing, unchanged

| Key                     | Value                         | Meaning                                             |
| ----------------------- | ----------------------------- | --------------------------------------------------- |
| `sync.servers.nostr`    | JSON array of `wss://` URLs   | Nostr-Relays the person added                       |
| `sync.servers.iroh`     | JSON array of `https://` URLs | iroh-Relays the person added                        |
| `sync.servers.disabled` | JSON array of URLs            | built-in and added servers switched off, both kinds |

`ServerConfig::effective_nostr_relays()` and `effective_iroh_relays()` stay the definition of "in use by the person's
choice".

## New: Grace record

Key `sync.servers.grace`. Absent means no grace period.

| Field       | Type     | Rule                                                                                 |
| ----------- | -------- | ------------------------------------------------------------------------------------ |
| `startedMs` | u64      | Unix ms of the last change that removed a relay                                      |
| `endsMs`    | u64      | `startedMs` + 30 days                                                                |
| `nostr`     | string[] | the Nostr-Relays in use **before** the change, empty when no Nostr relay was removed |
| `iroh`      | string[] | the iroh-Relays in use **before** the change, empty when no iroh relay was removed   |

Derived, never stored:

- **Phased-out relays** of a kind: the record's list minus the effective set. These are what settings show (R11).
- **Live**: `now < endsMs` and the record still has a phased-out relay and not every other listed device has applied.
  A record that is not live is cleared by the follower.

State changes of the record:

```text
(no record) --change removes a relay--> live
live --another change removes a relay--> live (lists merged, clock restarts)
live --end now for a relay--> live (relay leaves its list) | cleared (no phased-out relay left)
live --endsMs passed | every other listed device applied--> cleared
```

## New: Applied marker

Key `sync.servers.applied.<device pubkey in lowercase hex>`; value: lowercase hex SHA-256 of the stored lists
(contracts/preferences.md, "Config hash"). Written only by the device it names, after it applied the plan the lists
produce. One per device that runs a version with this feature.

A device is **applied** when its marker equals the hash of the current stored lists. **Every other listed device
applied** is evaluated against the effective device list's devices (not removed devices, not this device).

## Derived: Relay plan

A pure function of `(ServerConfig, Option<Grace>, all_applied, home_missing, now)` in `servers_grace.rs`:

| Output      | Rule                                                                                            | Used by                         |
| ----------- | ----------------------------------------------------------------------------------------------- | ------------------------------- |
| `nostr`     | effective Nostr relays, plus the record's `nostr` when the record is live                       | presence loop (publish, listen) |
| `iroh_map`  | the record's `iroh` when the record is live and it is not empty, else the effective iroh relays | `SyncNode::apply_relays` (home) |
| `iroh_dial` | effective iroh relays, plus the record's `iroh` when the record is live                         | every sync dial (R1, R2)        |

`iroh_map` is widened to the record's relays plus the effective ones while the endpoint has had no home relay for 60
seconds (research R4, "Guard when the old set is dead"); the follower tracks that state, the pure function takes it as
an input (`home_missing`).

Invariants: `iroh_map` is never empty unless the person has no iroh relay at all (then `RelayMode::Disabled`, as
today); every entry of the three outputs is a valid relay URL of its kind (invalid ones are logged and dropped, as
`parse_relay_urls` does today); `nostr` and `iroh_dial` hold at most 20 entries.

## Why not another place

- A new table would need a CRDT migration and a sync change for two small values; preferences already sync, apply
  per key with last-writer-wins, and the lists use them.
- `_no_sync` tables (device-local) cannot carry the marker: the point is that the others read it.
- Last-writer-wins on `sync.servers.grace` can lose a concurrent change from two devices at once. The record is derived
  from the lists, both devices wrote the same kind of data, and the next change rebuilds it; the cost is a shorter or
  longer grace, never a lost list. Marked as a deliberate simplification in the code.
