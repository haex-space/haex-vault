# Feature Specification: Adopt haex-crdt 0.6

**Feature Branch**: `feat/118-adopt-haex-crdt-0.6`

**Created**: 2026-12-09

**Status**: Implemented (manual T057 open)

**Input**: User description (operator, 2026-12-09): update haex-vault to haex-crdt 0.6.0. Give every synced table a
primary key of one id column, replace haex-vault's own parking of remote changes with the holds of the crate, and sign
every change with a real signature provider that uses the device key. The decisions of the same session are below.

## Background

haex-vault pins haex-crdt to a commit from before its first tagged releases (v0.1.0 plus 131 commits). Release 0.6.0
(tag `v0.6.0`, published 2026-12-09) changes three things haex-vault has to adapt to. Its upgrade notes are in the
crate's README, section "Upgrading to 0.6".

1. **One key column per synced table.** A synced table needs a primary key of exactly one column. That column is
   `NOT NULL` and is not a foreign key. The crate refuses to open a store that breaks this rule. The rule exists because
   primary keys travel unencrypted, also to a future sync server, so they hold an id and never user data. Natural keys
   move to `UNIQUE` indexes, whose collisions the crate resolves by last-writer-wins.
2. **The crate holds what cannot apply yet.** The crate keeps remote change groups that cannot apply yet and retries them
   by itself. Examples are a missing table or column, a row whose `NOT NULL` cells arrive in different batches, a
   constraint that is still violated, and a signer that is not known yet. It also records the pull progress per origin.
   haex-vault does all of this today with its own code. The extension sync of spec 017 (R10, R11) parks groups per
   extension, replays and refetches them, keeps rows split across batches in memory, and stores progress per origin.
3. **Every change is signed.** A store signs each column when it writes it and refuses every remote change that has no
   valid signature. haex-vault configures a no-op provider today. 0.6.0 offers that provider only to tests.

Seven synced tables of haex-vault break the key rule: `preferences`, `vault_key_envelopes`,
`haex_passwords_pass_details`, `haex_passwords_group_items`, `haex_contacts_phone_runs`, `extension_kv` and
`model_checks`. The last two were found while planning. The shell layout tables of migration 0019 (`workspaces`,
`shell_windows`, `shell_window_tabs`) also broke it, but migration 0020 dropped them. They exist in no vault and are not
part of this spec.

Extensions create synced tables of their own through their migrations. haex-vault does not check their keys today, so
one extension migration could stop the whole vault from opening under 0.6.0. The first-party extensions of
`haextension` already keep the rule.

## Decisions

Decided by the operator on 2026-12-09:

- **One spec, three parts, in this order:** re-key the tables, replace the parking with the crate's holds, then add a
  real signature provider.
- **The new key is a name-based UUID (version 5).** It is derived from the old key columns wherever those hold only
  internal ids, and is random otherwise. In all seven tables the old key consists of internal ids: device UUIDs, item
  UUIDs, extension ids, model ids, the random `key_id` and a device public key, and names defined in code (preference
  names, check names) or by an extension (its key-value keys). So all seven use the derived form. The same logical row then gets the same key on every device. Two devices that write it concurrently merge
  column by column, instead of colliding on the `UNIQUE` index of the old key.
- **Pin a release tag**, not a commit: the first release that has the function for derived keys (see below),
  `v0.6.1`; `v0.6.2` follows, because 0.6.1 made a large write transaction quadratic (haex-crdt spec 006), and
  `v0.6.3`, because 0.6.2 left a renamed column's values under the old name (haex-crdt spec 007).
- **The derived key comes from haex-crdt.** A migration is plain SQL, and SQLite cannot compute a UUID version 5.
  haex-crdt therefore offers one function for derived keys, as a SQL function that migrations can use and as a Rust
  function for inserts at run time. Both give the same key for the same values. That the same logical row gets the
  same key on every device is a sync concern, so it belongs in the crate (decided 2026-12-09).
- **The device key is loaded or created in the bootstrap hook.** The crate runs that hook after the migrations and
  before it signs anything, in one transaction. Creating the key and storing it therefore commit together or not at
  all (decided 2026-12-09).

Decided earlier, for the crate (haex-crdt session of 2026-12-09):

- **No compatibility handling for other users' data.** haex-vault has no users and no extensions of other authors yet,
  so nothing written by an older version has to be accepted from another person's device.

Decided by the operator on 2026-12-10:

- **haex-vault migrates only its own tables.** An installed extension whose synced table breaks the key rule is not
  migrated by haex-vault. Its data stays on the device, out of the sync, and the extension does not start. The extension
  can release a new version whose migrations move the rows into a table keyed by one column and drop the old one; that
  update installs and its migrations run, and the extension starts again (FR-005b).

Decided by the operator on 2026-12-15, after a link to a new device failed at 99 % (research R12):

- **A device that signs a value of another device says so.** The first open after the update signs every value the
  vault holds, also the values other devices wrote, under their existing timestamp. A signature of the format `0x01`
  claims that the signing device wrote the value; the check refuses it for any other author. That is right, so the
  signature of a value the signer did not write gets its own format, `0x02`, "vouched for by device D". It keeps the
  author's timestamp, so the order of conflicting writes does not change.
- **Only authenticated legacy values are signed again once.** A value with a cryptographically valid `0x01` signature
  by this still-active device and another known HLC author whose removal limit is met stays as it is until the repair
  pass runs. No other device accepts it before. Invalid or unauthenticated signatures are not vouched for by the
  repair.
- **Nothing else is relaxed.** `0x01` keeps the binding of signer and author. A removed device never vouches.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - The re-keyed tables keep every value and merge across devices (Priority: P1)

After the update, a person opens a vault that already holds preferences, key envelopes, password entries in groups,
and phone sync state. Everything is still there and behaves as before. When two of their devices change the same
vault-wide preference at the same time, both devices end up with the same single value.

**Why this priority**: 0.6.0 refuses to open a vault whose synced tables break the key rule. Without this story no
vault opens after the update.

**Independent Test**: Open a vault created by the current version, with rows in all seven tables, under the new
migrations, and compare every row before and after. Then let two devices write the same preference concurrently and
sync. The migration needs the crate's function for derived keys, so this story runs on the new pin, together with
the update (see plan, "Order of the work").

**Acceptance Scenarios**:

1. **Given** a vault with rows in the seven tables, **When** it is opened after the update, **Then** every row is still
   there with all its values, and every read and write of the app finds it by the same natural key as before.
2. **Given** the same row in the same vault on two devices, **When** both devices have migrated, **Then** both give
   the row the same new key.
3. **Given** two devices, **When** both set the same vault-wide preference while offline and then sync, **Then** both
   hold one row with the newer value, and no change group stays held.
4. **Given** the migrated vault, **When** the crate checks the key rule, **Then** every synced table passes.

---

### User Story 2 - Extension data that cannot apply yet waits as before, kept by the crate (Priority: P1)

A person syncs two devices on which an extension is installed at different versions, or only on one device. Changes to
the extension's tables wait on the device that cannot apply them yet. They apply once the extension is installed or
migrated there, as they do today. A person who deletes an extension's data does not get the waiting changes back. An
extension whose waiting changes grow too large shows the same status as today.

**Why this priority**: The crate now does this work. Two hold systems side by side would disagree about which group
waits and how far the progress of an origin may advance.

**Independent Test**: Every behaviour that today's park tests check (missing table or column, waiting behind an earlier
group of the same extension, waiting for a data deletion that has not been cleared up yet, dev extensions, refetch, the
limit, and discarding on "delete data") gives the same outcome with the crate's holds.

**Acceptance Scenarios**:

1. **Given** a device without an extension, **When** changes to that extension's tables arrive, **Then** they wait, and
   they apply in their original order once the extension is installed.
2. **Given** an extension that has waiting changes, **When** later changes to that extension arrive, **Then** they wait
   behind the earlier ones, and changes to other extensions and to the core tables still apply.
3. **Given** the waiting changes of one extension reach 256 MiB, **When** more arrive, **Then** the extension shows the
   status "parked limit" as it does today, and the origin's progress does not move past what was not kept.
4. **Given** waiting changes of an extension, **When** the person deletes that extension's data, **Then** the waiting
   changes up to the deletion are dropped and never apply.
5. **Given** a vault that has legacy parked groups, **When** every unsigned group's HLC origin is this device, **Then**
   the crate holds the groups and imports their progress. **When** any unsigned group has a foreign HLC origin, **Then**
   the vault opens, the legacy source tables remain intact, and no unsigned foreign group is re-signed or discarded.
6. **Given** an installed extension with a synced table keyed by several columns or by a column that admits `NULL`,
   **When** the vault opens after the update, **Then** it opens, the table keeps every row on this device but no longer
   syncs, and the extension shows that a table is incompatible instead of starting. **When** a new version of the
   extension moves the rows into a table keyed by one column, **Then** it starts again.

---

### User Story 3 - Only changes signed by a device of the vault apply (Priority: P1)

Every change a device writes carries a signature made with that device's key. A device applies a change only if a
device on the vault's device list signed it. A forged or stripped change is refused and recorded as a security event,
and sync goes on with everything else. A device that was removed from the vault can no longer change anything after its
removal. A newly linked device can check the changes it receives from its first sync on.

**Why this priority**: 0.6.0 refuses every unsigned change and offers the no-op provider only to tests. Without a real
provider, no change syncs after the update.

**Independent Test**: Two linked devices sync both ways, and every change they exchange verifies. A third party sends a
change with a wrong, missing or foreign signature: it is refused and logged, and the valid changes of the same batch
apply. A removed device's change from after its removal is refused.

**Acceptance Scenarios**:

1. **Given** two linked devices, **When** either writes, **Then** the other applies the change, and the change's
   signature belongs to the writing device.
2. **Given** a change whose signature is wrong or missing, **When** it arrives, **Then** it is refused, a security
   event naming the sending device is written to the diagnostic log, and the other changes of the batch apply.
3. **Given** a device removed from the vault, **When** a change of it arrives that was written after its removal,
   **Then** it is refused. Its changes from before the removal still apply.
4. **Given** a change signed by a device this device does not know yet, **When** it arrives, **Then** it waits, and it
   applies as soon as a device list naming that device arrives.
5. **Given** a device that has just been linked, **When** it syncs for the first time, **Then** it can check every
   change it receives, and nothing waits forever for want of a device list.
6. **Given** a vault from before the update, **When** it is opened for the first time after the update, **Then** every
   value it holds is signed once under its existing timestamp, and the next sync ships its whole content once.

---

### User Story 4 - Values another device wrote reach every device, vouched for by the device that signs them (Priority: P1)

A vault holds values that another device wrote, for example the contacts and chats of the phone, which the desktop
signed at its first open after the update because the phone was not updated yet. Every device must be able to check
and apply values that satisfy the effective device list and removal limits, and a newly linked device must receive
them. The signature says who vouches for a value, and it never claims that the vouching device wrote it.

**Why this priority**: Without it a new device never receives these values, and the link of a large vault fails at its
end because a device list among them is missing (research R12). The same values are refused on every sync with a
third device.

**Independent Test**: After the repair pass, a vault whose store holds valid values of two active devices, signed by
one of them, links a new device. The new device applies every value, none is refused, and the device list of every
generation is present.

**Acceptance Scenarios**:

1. **Given** a device that signs a value whose author is another device of the vault, **When** it signs, **Then** the
   signature has the format `0x02`, names the signing device, and the value keeps its timestamp.
2. **Given** a `0x02` signature of a device on the effective device list, **When** a value arrives with it, **Then** it
   is valid only if the HLC author is also known on that list, active or removed, and, if removed, the HLC is at or
   before that author's removal limit. **Given** a signature from a removed vouching device, a value beyond its removed
   author's limit, or a signature that does not verify, **Then** the value is refused as a security event.
3. **Given** a `0x01` signature whose signer is not the author, **When** the value arrives, **Then** it is still
   refused.
4. **Given** a vault whose values have a cryptographically valid `0x01` signature by this device but name another
   known author, **When** the repair release opens it, **Then** each eligible value whose author removal limit is met
   is signed again as a `0x02` once, queued for resend, and no other value is touched.
5. **Given** a new device that links after the repair pass, **When** the snapshot arrives, **Then** it holds all valid
   values and none is refused only because the signer and author differ.

---

### Edge Cases

- **A fresh vault, or the first open after the update.** The crate signs while it opens: the upgrade pass signs
  every value, and migrations write rows. The device key must exist by then. Today the key is created only after the
  vault has opened. It can only be stored once the database exists (see FR-015).
- **Device lists themselves.** They are rows of a synced table and are signed with the vault's identity key. A new
  device must be able to check them before it knows any device's key. Otherwise every page of its first snapshot
  waits, and a large vault overflows the hold limit (see FR-016).
- **A device of the same vault that still runs an older haex-vault** sends unsigned changes. They are refused until
  that device is updated. No compatibility is kept (see Decisions).
- **Imported password entries** may reuse the id of the source. The derived key of their details and group rows is
  still unique, because it derives from that item id.
- **Preference names that embed data** (for example `models.context.{model_id}`) go into the derived key only through
  the hash. The key never holds them as plain text.
- **Frozen migrations.** A migration that has already run cannot change by one byte (the crate reports
  `MigrationContentDrift`). The re-keying therefore happens in new migrations that rebuild the tables.
- **A rebuild drops tables.** Dropping a table fires no triggers and writes no delete markers. The rebuild must neither
  lose the values nor make other devices delete rows.
- **An interrupted upgrade pass** resumes on the next open (0.6.0 signs in committed batches).
- **An extension table with a key that breaks the rule** would stop the vault from opening. Its migration is refused
  instead (FR-005a); the extension then fails to install or update, as with any other refused migration.
- **An extension installed before the rule** may already own such a table. It leaves the sync and the extension stops
  (FR-005b); changes other devices send for it wait in the extension's hold scope.
- **A value signed twice.** A device signs a value of another author as `0x02` and later the author's own device
  sends it with `0x01`. Both are valid. The crate keeps the values by timestamp, so the same value does not apply
  twice.
- **A `0x02` signature of the author itself** is refused: the format exists for values someone else wrote, and one way
  to sign a value keeps the check unambiguous.
- **A removed device as the vouching signer**: its `0x02` signatures are refused whatever the value's timestamp,
  because the timestamp belongs to the author and says nothing about when the removed device vouched. If the HLC author
  is removed but the vouching signer is active, the author's removal limit still applies: an HLC at or before that
  limit may be vouched for; a later HLC is refused.
- **A group dropped as older than an extension's data deletion** (`purge_hlc`) is dropped as today, not held.

## Requirements _(mandatory)_

### Functional Requirements

**Re-keying (User Story 1)**

- **FR-001**: Every synced table MUST have a primary key of exactly one column. That column MUST be `NOT NULL` and MUST
  NOT be a foreign key, so that a vault opens under the key rule of haex-crdt 0.6.0.
- **FR-002**: `preferences`, `vault_key_envelopes`, `haex_passwords_pass_details`, `haex_passwords_group_items`,
  `haex_contacts_phone_runs`, `extension_kv` and `model_checks` MUST get a new key column. Its value MUST be a name-based UUID (version 5), derived from
  the row's old key values under one namespace that belongs to haex-vault, with haex-crdt's function for derived
  keys, in the migration and at run time alike.
- **FR-003**: The old key columns MUST stay `NOT NULL` and become `UNIQUE` together. Their foreign keys MUST stay in
  place as foreign keys of ordinary columns.
- **FR-004**: The migration MUST keep every row and every value of the seven tables, including their sync metadata. The
  rebuild MUST NOT make other devices delete rows.
- **FR-005**: Every read, write and delete of the seven tables MUST keep finding rows by their natural key. Every insert
  MUST set the derived key.
- **FR-005a**: An extension migration that creates or changes a synced table whose primary key breaks the rule of
  FR-001 MUST be refused with an error that names the table, before it changes anything. Extension SQL MUST be allowed
  to call haex-crdt's SQL function for derived keys, so that an extension can derive the keys of its own rows.
- **FR-005b**: An installed extension's synced table whose primary key breaks the rule of FR-001 MUST NOT stop the vault
  from opening. The table MUST keep its name and every row on the device and MUST leave the sync, before the crate
  checks the rule. Whether a key breaks the rule MUST be decided by the crate's own check. The extension MUST NOT start
  while it owns such a table, and MUST show the error `incompatible_table`; its pending migrations MUST still run first,
  so that a new version can move the rows into a table keyed by one column and start again. The old table can be read
  and dropped but not written, since the crate treats every table not named `_no_sync` as synced when it rewrites a
  write; a new version changes values in the `SELECT` that moves them.
- **FR-005c**: haex-crdt 0.9 syncs a `UNIQUE` index over `NOT NULL` columns only as a merge index, whose name ends in
  `_merge`: two rows that collide on it become one, column by column, the later write wins. An extension's
  `CREATE UNIQUE INDEX` on a synced table that the crate refuses for its name alone MUST be created under
  `<name>_vault_merge`, and an installed one MUST be renamed before the crate checks its rules, with every row
  unchanged. The suffix `_vault_merge` is reserved for this: a migration MUST NOT create an index under such a name, so
  a `DROP INDEX <name>` of a later migration drops the renamed index and never one the extension named itself. A unique
  rule that cannot be renamed (inline in the table, partial, over an expression) MUST be refused in a migration as in
  FR-005a, and an installed table that has one MUST be handled as in FR-005b. Tables on this device only keep their
  keys and indexes as written.
- **FR-005d**: haex-crdt keeps the values a unique collision displaces in its synced table `haex_conflicts`. Deleting
  an extension's data MUST delete the entries of its tables up to the removal.

**Holds (User Story 2)**

- **FR-006**: haex-vault MUST hand every remote change to the crate's apply. The crate holds, retries and counts
  progress. haex-vault's own parking, replay, refetch, in-memory hold of split rows and per-origin progress MUST be
  removed, together with their tables.
- **FR-007**: Each extension MUST be its own hold scope, so that changes to one extension wait behind its earlier held
  changes without stopping other extensions or the core tables.
- **FR-008**: haex-vault MUST hold, in the crate, a change group that today's park rules would park for a reason of its
  own: waiting for an extension's data deletion to be cleared up, a dev extension owning the prefix here, or a group
  that needs a fresh copy. It MUST drop a group older than an extension's data deletion, as today.
- **FR-009**: The limit MUST be 256 MiB per extension. Reaching it MUST show the existing "parked limit" status of the
  extension.
- **FR-010**: Deleting an extension's data MUST discard that extension's held groups up to the deletion.
- **FR-011**: On the first open after the update, haex-vault MUST move parked groups and progress into the crate only
  when it can preserve the signature-origin binding. It MAY re-sign an unsigned group only when its HLC origin matches
  this device's UUID. If any unsigned group has a foreign or malformed origin, the import MUST fail before writing to
  the crate or dropping either legacy table; the vault MUST keep those source rows intact.
- **FR-012**: Pulls MUST request from the crate's progress and report what the peer served. Sending, paging and
  filtering changes MUST order by their delivery stamp, not by their write timestamp.

**Signatures (User Story 3)**

- **FR-013**: Every build except tests MUST configure a signature provider that signs every column a device writes
  with that device's key.
- **FR-014**: A remote change MUST count as valid only when its signature verifies against the key of a device on the
  vault's effective device list. A removed device's changes MUST count as valid up to its removal limit and as invalid
  after it. A key on no device list known so far MUST make the change wait. Learning a new device list MUST retry the
  waiting changes.
- **FR-015**: The device key MUST be known to the provider before the crate first signs anything. haex-vault MUST
  load it, or create and store it, in the bootstrap hook, in the transaction of that hook. A first open that breaks
  off MUST leave either no key, and then nothing signed, or a stored key.
- **FR-016**: A newly linked device MUST be able to check every change of its first sync. The link code is the anchor
  of trust. Right after both sides have proved the code, before the first snapshot page, the host MUST send the vault's
  public identity key and every valid device list. The new device MUST check the lists against that key and give
  their device keys to its provider. The same MUST hold for resuming a link and for admitting a copy.
- **FR-017**: A refused change MUST be written to the diagnostic log as a security event, naming the sending device.
  Sync MUST go on with the other changes.
- **FR-018**: haex-vault MUST depend on haex-crdt by a release tag, the first one with the function for derived keys. The error variants of the removed signature
  errors of the crate MUST go with them.
- **FR-019**: A device that signs a column whose HLC origin is another device MUST sign it as `0x02`; a column it
  wrote itself MUST stay `0x01`. The timestamp of the column MUST NOT change.
- **FR-020**: A `0x02` signature MUST count as valid only when the signing device is on the vault's effective device
  list and not removed, the HLC origin is another known device on that list (active or removed), the origin's HLC is at
  or before its removal limit if it has been removed, and the signature verifies under the attestation domain. A
  `0x02` signature MUST NOT verify as `0x01` or the other way round.
- **FR-021**: A `0x01` signature MUST keep the binding of signer and HLC origin (FR-014).
- **FR-022**: After the repair release, a column MUST be signed again as `0x02` and queued for resend, once, only when
  this device is still active on the effective device list, its stored signature is `0x01`, the signer is this device,
  that signature verifies under the `0x01` domain, and its HLC author is another known device. If the HLC author is
  removed, its HLC MUST be at or before that author's removal limit. Columns with missing, malformed, unknown-signer,
  or cryptographically invalid signatures MUST NOT be vouched for by this repair. Columns whose signature verifies MUST
  NOT be touched. The pass MUST resume after an interruption.
- **FR-023**: After FR-022 has repaired eligible stored signatures, a link MUST deliver every valid column of the
  snapshot to the new device without a refusal solely because its vouching signer is not its HLC author, so no valid
  device list and no valid row of another author is missing at its end. The provider change fixes future writes and
  snapshots that do not contain eligible unrepaired signatures; an affected existing vault needs the repair release
  before it can meet this requirement.

### Key Entities

- **Device key**: the key pair of one device of a vault. Its public half is on the device list, its secret half never
  leaves the device. It signs every change the device writes.
- **Device list**: the signed, generational list of a vault's devices. It holds each device's public key and, for a
  removed device, the timestamp after which its changes no longer count.
- **Held group**: a group of remote changes, with one origin and one timestamp, that the crate keeps until it can apply
  it. It has a scope (an extension or none) and a reason.
- **Progress**: the newest timestamp per origin that a device has received completely. It is what a pull asks the peer
  to continue from.
- **Attested column**: a column signed by a device of the vault that did not write it. Its signature has the format
  `0x02`; the timestamp is the author's. It proves that the signing device held the value, not who wrote it.
- **Derived key**: the new one-column key of a re-keyed row, a name-based UUID of the row's old key values.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A vault created by the current version, with rows in all seven tables, opens after the update with all
  of its rows and values unchanged.
- **SC-002**: In every scenario of the sync tests, including concurrent writes of the same preference on two devices,
  the devices converge, and no change group is still held at the end.
- **SC-003**: No change without a valid signature of a device on the vault's device list is ever applied. In every test,
  the valid changes of a batch that also carries a forged change apply.
- **SC-004**: Every outcome that today's park tests check is reached with the crate's holds.
- **SC-005**: haex-vault no longer contains its own code for parking, replaying, refetching or holding remote changes,
  or for storing sync progress.
- **SC-006**: In a vault that holds valid columns of two active authors, signed by one device, every column verifies on
  a second device and on a newly linked one, and no `haex-security` line is written for it.
- **SC-007**: After the repair pass, no repair-eligible column carries a `0x01` signature whose signer is not its
  author, and the pass changes no column whose signature verified or whose old signature is not cryptographically
  valid under the original column domain.

## Assumptions

- **Every device of a vault is updated together.** There are no users yet, so the wire keeps no compatibility with
  older haex-vault versions.
- **Existing vaults survive.** The operator's own devices hold real vaults, so the update migrates them without losing
  data, even though no other users exist.
- **The trust model of haex-crdt spec 003 applies.** Every device of a vault may write any value. A valid signature
  proves that a device of the vault made or forwarded the change.
- **The device key stays the key it is today.** It is the device's secp256k1 key (BIP-340), which already signs device
  lists and handshakes. The crate does not care which algorithm signs.
- **A device learns new members through device lists that a known main device signed.** In the sync between devices
  that are already linked, a new list therefore always applies. Changes of the new device that arrive before it wait
  until the list has applied.
- **The first sync after the update ships each vault's whole content once.** This is how 0.6.0 works and is accepted.
- **A vouching device may have seen a value tampered with.** Every device of a vault may write any value (above), so a
  `0x02` adds no power to a trusted device: a tampered value with an old timestamp loses against every newer write. A
  removed device is excluded.
- **Out of scope**: encrypting values or keys for a sync server, changes to the extension SDK, and the chat outbox and
  prompt parking, which have nothing to do with sync.
