# Research: Adopt haex-crdt 0.6

Decisions behind [plan.md](plan.md). The crate's upgrade notes are in its README, section "Upgrading to 0.6".

## R1. Pin and order of the work

**Decision.** Pin `haex-crdt` by `tag = "v0.6.1"`.

The first commit that builds against 0.6.1 has to carry three things together:

- the re-key migration;
- the device-key provider, with verification against the device lists;
- signatures and delivery stamps on the wire.

It also takes over every API change of 0.6:

- `DatabaseConfig` gains `hold_limits` and `hold_policy`.
- `ApplyReport::skipped_unknown_table`, `skipped_unknown_column`, `SkipReason::MissingTable` and `UnknownColumn` are
  gone.
- `ApplyOutcome::groups` and the counters `held`, `released`, `discarded`, `refused` and `unique_cleared` are new.
- `ColumnChange::delivered_at` is new.
- `Error::SignatureVerificationFailed` and `UnexpectedSignatureUnderNoop` are gone.
- `NoopSignatureProvider` exists only behind `test-support`.

**Rationale.**

- 0.6 checks the key rule of every synced table on every open, so no vault opens before the re-key.
- The re-key needs `crdt_derived_id`, which only 0.6.1 has.
- The no-op provider is not available to a build of the app.
- The wire `Change` drops `sig` today (`sync/change.rs:85-97`), so every remote change would be refused.

**Alternatives.**

- _Re-key on the old pin first._ No UUID v5 is available in SQL on the old pin.
- _Fill the ids in Rust after the migration._ The new key column has to be `NOT NULL` when the crate checks the rule
  right after the migrations.
- _Enable `test-support` in the app for a transition._ That puts a provider that attests nothing into a release build.

## R2. Namespace and values of a derived key

**Decision.** haex-vault uses one namespace UUID, defined in `sync/row_ids.rs`. The table name is the first value, and
the old key columns follow in the order of the old primary key, with their SQLite types:

- `preferences`: `vault_device_uuid` TEXT, `key` TEXT
- `vault_key_envelopes`: `key_id` BLOB, `recipient` BLOB
- `haex_passwords_pass_details`: `item_id` TEXT
- `haex_passwords_group_items`: `item_id` TEXT
- `haex_contacts_phone_runs`: `vault_device_uuid` TEXT
- `extension_kv`: `vault_device_uuid` TEXT, `extension_id` TEXT, `key` TEXT
- `model_checks`: `vault_device_uuid` TEXT, `model_id` TEXT, `check_name` TEXT

**Rationale.**

- With the table name as the first value, the same values in two tables give two ids.
- One namespace is enough, and there is one constant less to keep fixed.
- The types matter: the crate spells a BLOB differently from text, so a call at run time has to bind `Value::Blob` for
  the envelopes.

**Alternatives.**

- _One namespace per table._ Seven constants that must never change, and no gain over the table-name value.
- _The existing joined-string helpers_ (`contacts/ids.rs`, `passwords/ids.rs`). The SQL function cannot reproduce them.

## R3. Shape of the re-key migration

**Decision.** One migration, `0077_single_column_keys`. It rebuilds each table in four steps, separated by
`--> statement-breakpoint`:

1. create `<t>_new` with `id TEXT PRIMARY KEY NOT NULL`, every old column, and `UNIQUE (<old key>)`;
2. copy every row with `crdt_derived_id(…)`, `haex_hlc_no_sync` and `haex_column_hlcs_no_sync`;
3. drop `<t>`;
4. rename `<t>_new` to `<t>` and recreate the old indexes.

Signatures are not copied. `HAEX_TRIGGER_VERSION` goes from 47 to 48.

**Rationale.**

- The crate runs a migration with foreign keys off, and checks them before the commit. A rebuild therefore does not
  cascade into child tables. None of the seven tables is the target of a foreign key.
- `DROP TABLE` writes no delete markers.
- The crate re-signs a table that has no CRDT trigger after the migrations (spec 005 FR-008). It also gives a former
  key column the HLC of its row, so that column ships and an empty device can create the row.
- Copying the signature map would be useless: every old signature covers the old row key.
- The trigger version changes because the tracked columns of these tables change.

**Alternatives.**

- _Seven migrations._ The handshake compares the migration count anyway, so more migrations gain nothing, and one
  migration keeps the step atomic.
- _Keeping the old key and adding a generated id._ 0.6 refuses a composite key, whatever else the table has.

## R4. Delete markers with the old key

**Decision.** Leave them. Quickstart asks the operator to sync every device before updating it.

**Rationale.** A delete marker from before the update names the row by its old key (`{"vault_device_uuid":…,"key":…}`).
The columns still exist, so the marker still finds the row, and the crate keeps a row whose columns are newer than
the delete. Only one case is open: a device that had not received a delete before its update. That device sends the
row again in the first sync after the update, so the deleted row comes back. Syncing every device before the update
closes this case. There are no users besides the operator.

**Alternative.** _Rewriting the crate's delete log in a migration._ The delete log belongs to the crate, and a
consumer migration must not write it.

## R5. Column signature format

**Decision.** The signature bytes are `0x01 ‖ x-only device pubkey (32 bytes) ‖ BIP-340 signature (64 bytes)`. The
signature covers `SHA-256("haex-column/v1" ‖ preimage)`, made by `signing::sign` with a new `Domain::Column`. The
crate stores the bytes as lowercase hex (contracts/column-signature.md).

**Rationale.**

- `verify_column(preimage, sig)` gets no signer, so the signer has to be in the bytes.
- The version byte lets a later format exist beside this one.
- A domain tag of its own keeps a column signature from passing as any other signature of the device key, such as a
  handshake or a device list.

**Alternative.** _An author id beside the signature._ The crate passes only the signature to `verify_column`.

## R6. Device key and trusted signers

**Decision.** `HaexBootstrap::bootstrap` loads or creates the device key with `ensure_device_keys(tx, …)` in the hook's
transaction, and hands the secret to the provider. In the same transaction it reads the trusted signers:

- every device on the effective device list, checked against the vault's public key;
- every removed device, with its `limit_hlc`;
- the own public key.

After every apply or local write that changes `device_lists`, haex-vault reloads the signers and calls `retry_held`.

**Rationale.**

- The hook runs after the migrations and before the crate first signs. Creating and storing the key therefore commit
  together (FR-015).
- The upgrade pass verifies the values a rebuild copied. Those carry the store's own signatures, so the own key has to
  be trusted even before the first device list names it, as in a fresh vault.
- `session.rs:369-371` already detects a pull that changed `device_lists`.

**Alternative.** _Loading the key after open, as today._ The crate signs while it opens, so the key would come too late.

## R7. One-time import of parked groups and progress

**Decision.** After `Database::open`, one Rust step runs if `sync_parked_groups_no_sync` still exists:

1. read every parked row;
2. sign an unsigned change with the device key only when its HLC origin is this device;
3. call `import_held` with the row's prefix as scope, its reason, and `refetch` for rows marked `refetch`;
4. call `import_progress` with the vector of `sync_progress_no_sync`;
5. if all unsigned changes can be signed without changing their origin, drop both tables in one write; otherwise
   leave both tables and the crate's progress untouched.

Afterwards, `DEVICE_TABLES` and the "sync-state" entry of `local_data/registry.rs` no longer list the two tables.

**Rationale.**

- A migration is SQL and cannot call `import_held`.
- The bootstrap hook gets a transaction, not the `Database` that `import_held` belongs to.
- The parked changes carry no signature. The crate refuses an unsigned change on retry, and the original author key
  cannot be recovered from a foreign device's HLC. Re-signing such a row with this device's key would violate the
  signer-to-origin binding. If any unsigned parked row has a foreign or malformed origin, the step stops before
  importing progress or dropping either old table; those rows remain available for a future migration with a
  verifiable provenance path.
- A vault created after the update has empty tables, and the step only drops them.

**Alternative.** _Dropping unsigned foreign groups or re-signing them under a bypass format._ The first loses held data;
the second lets any trusted peer attribute signed changes to another device. Both violate the signature-origin rule.

## R8. Mapping today's park reasons to the crate's holds

| Today (`inbound_park.rs`)                     | With 0.6                                                                                                         |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `missing_table`, `missing_column`             | The crate's own `MissingTable` / `MissingColumn`                                                                 |
| `after_parked`                                | The crate's `AfterHeld`, within the extension's scope                                                            |
| `awaiting_purge`                              | `Hold::Reason("awaiting_purge")` from `ExtensionHolds`                                                           |
| `dev_version`                                 | `Hold::Reason("dev_version")`                                                                                    |
| `outdated_origin` (waits and blocks progress) | `Hold::Refetch`. The crate asks the policy before it checks for missing tables.                                  |
| `refetch` rows and pull floors                | The crate's refetch flag. It discards the group when the peer did not return a fresh copy through its HLC.       |
| Older than `purge_hlc`                        | Dropped before the apply, as today. `discard_held(prefix, purge_hlc)` on purge.                                  |
| Limit (progress waits)                        | `RefusalReason::Limit`. Progress stays below the group, and the extension is marked `parked_limit`.              |
| Split rows in memory (`inbound_hold.rs`)      | The crate holds a group whose row cannot be created yet (`Constraint`) and releases it with the rest of the row. |
| Unknown non-extension table aborts the pull   | Kept as a check before the apply.                                                                                |

**Rationale.** The crate asks the policy first (`classify.rs`, "The policy comes first, so it can answer `Refetch` for
a group a missing column holds"). The three reasons of haex-vault's own therefore stay exact. Everything else is
already what the crate does.

## R9. Link trust anchor

**Decision.** A new `LinkMessage::Trust { vault_pubkey, lists: Vec<StoredList> }`, appended after `ResumeAccept`.

- On a first link, the host sends it right after `Decision{accepted:true}`, before `Plan`. On resume, it sends it
  right after `ResumeAccept`.
- The joiner checks every list with `StoredList::check` against `vault_pubkey`. It refuses the link if no list is
  valid. Otherwise it loads the signers of the effective list before it receives the first page.
- Later, `store` checks that the vault public key of the snapshot equals the trusted one, and refuses the link
  otherwise.

**Rationale.**

- Both sides have proved the link code. The iroh connection ends at the endpoint that the proofs bind, so a message on
  it comes from the host.
- The lists carry the vault's own signature, so the joiner can check them without trusting the transport further.
- Without the message, every snapshot page would wait as `UnknownSigner`, and a large vault would cross the hold limit
  (spec, Edge Cases).

**Alternative.** _Sending the lists inside `Plan`._ That changes an existing message, and resume has no `Plan`.

## R10. Key rule for extension tables

**Decision.** haex-vault tests that the crate refuses an extension migration whose synced table breaks the key rule.
The crate recreates a table's triggers in the same schema-mode write and checks the key there, so the transaction rolls
back. haex-vault maps the crate's `CrdtSetupError::PrimaryKey*` to an extension migration error that names the table.
Extension SQL may call `crdt_derived_id`.

**Rationale.** The check exists in the crate already. A second parser in haex-vault would drift from it.

## R11. Security events

**Decision.** A refusal with `RefusalReason::Signature` writes
`log::warn!(target: "haex-security", "sync: refused change group {origin} {hlc} from device {peer}")` through the
diagnostic log. The batch's other groups apply, because the crate refuses per group.

**Rationale.** The diagnostic log is the only log haex-vault has. A target of its own lets the message-history page
(spec 117) filter for these events.

## R12. Values another device wrote, signed by this one (2026-12-15)

**Observed.** Linking a phone to the operator's desktop vault (202 MB) ran on the local network in 335 s and failed at
99 % on the phone: `the new device list does not check out: the new list is not valid on top of the snapshot (lists
in the snapshot: 3 (generations 1, 3, 4); passing their own check: 3; valid together: 1; …)`. The host holds the
generations 1, 2 and 3 and the link makes the fourth, so the snapshot lacked generation 2. During the transfer the
phone refused 242 change groups of the desktop's device as a security event.

**Measured** on a copy of the desktop's vault, read only, no values, only the signature and timestamp of each column:

- Every one of the 78 811 signed columns carries a signature of one key, the desktop's.
- 76 611 columns have the desktop as HLC origin. The signature belongs to its author.
- 2 200 columns in 13 tables have another device as HLC origin, most likely the phone, which still ran a version
  before the signatures. Contacts (986, 638, 285 and 224 columns), chat threads and members, preferences, providers, known
  devices, key envelopes, phone sync state, delete markers, and the device list of generation 2.
- The 242 refused groups were created within five seconds on the day the desktop updated, at its first open.

**Cause.** The crate's upgrade pass signs "every column a scan would ship … under the HLC it ships with. Values that
came from other stores are signed too; where they came from can no longer be checked" (haex-crdt
`database/sign_upgrade`). The pass asks the provider for a signature. `DeviceSigner::sign_column` signs with the device
key, `verify_column` then refuses any `0x01` signature whose HLC origin is not the signer's device (contract
"Verdicts", FR-014). So the desktop made signatures that no other device accepts. Nothing in the 0.6 adoption tested a
vault that holds a value of a device that is not updated yet.

**What cannot be kept.** The values were written before signatures existed, so they never had an author signature.
Signing them again destroys nothing. What a device can honestly say is that it held the value.

**Alternatives.**

- _Drop the binding for trusted signers._ The smallest change, and it repairs stored data without a pass. It loses the
  difference between "wrote" and "vouches for", and the binding is the one thing that makes a forged attribution
  detectable.
- _Write the values again under the signer's own HLC._ It breaks the order of conflicting writes: an old value beats a
  newer write of a device that has not synced yet. That is lost data.
- _Trust the snapshot only during a link._ The link code does prove the host. The values then still fail on every other
  device and on every later sync, so the new device would hold data that no device accepts.

**Decision.** A second signature format, `0x02` (contract "column signature"). It carries the vouching device's key and a
signature over a different domain tag (`haex-column-attest/v1`), so one cannot be replayed as the other. `sign_column`
reads the HLC from the preimage: another known origin gives `0x02`, the own origin `0x01`; an origin that cannot be
bound to a device is an error. `verify_column` accepts `0x02` only from a trusted, non-removed vouching signer and a
known author whose removal limit is met if removed. It refuses an attestation from a removed vouching signer whatever
the HLC, because the HLC is the author's and says nothing about when the removed device vouched. `0x01` is unchanged.

**New signatures need only the provider.** The upgrade pass of an old vault, a rebuilt table (spec 005) and a link all
go through `sign_column`, so future signatures use the right format. This does not rewrite the 2,200 values that an
affected vault already stored with a foreign-author `0x01` signature. Until the separate repair release runs, those
columns still fail verification and a link from that vault may still refuse them. A clean vault, or a snapshot without
those unrepaired signatures, works with the provider change alone.

**Repair of the values already signed.** The crate's pass runs once (`signatures_upgrade = complete`), and its routine
for values whose stored signature does not verify (`Values::Unverified`) is private. Three ways:

1. A public method of haex-crdt, `Database::resign_rejected_once(key)` (haex-crdt spec 010): it signs again, with the
   provider, only a well-formed `0x01` value signed by this device whose old signature verifies under the original
   column domain, while its known HLC author differs from this device. This proves that the stored value was held and
   signed by this device before the format changed. This device must still be trusted and not removed. A removed
   author's value is eligible only at or before that author's removal limit. The repair leaves missing, malformed,
   unknown-signer, cryptographically invalid, and other-device signatures alone; it also leaves values from a removed
   local signer and a removed author beyond its limit alone. Eligible values keep the same HLC, are queued for resend,
   and a persisted key makes a second call a no-op. **Chosen.** It is the routine the crate runs after a rebuilt table,
   made callable, and the crate keeps its own delivery clock and resend queue (spec 118 FR-022).
2. Delete the crate's `signatures_upgrade` key through the raw connection, so the pass runs again. Rejected: it signs
   every column (about 79 000) and queues each for resend.
3. Rebuild the preimage in haex-vault and write the signature map. Rejected: it duplicates the crate's preimage and
   would write the crate's columns from outside.

Until the repair ships, an affected vault stays as it is, and a new device receives the values only as far as a device
list reaches it (the link trust frame, spec 118 `contracts/link-trust.md`).

**Cost.** One crate release, then a pin bump. The repair pass signs about 2 200 eligible columns on the operator's
desktop. It does not turn arbitrary invalid or unauthenticated values into vouched values.
