# Implementation Plan: Adopt haex-crdt 0.6

**Branch**: `feat/118-adopt-haex-crdt-0.6` | **Date**: 2026-12-09 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/118-adopt-haex-crdt-0.6/spec.md`

## Summary

haex-vault moves from haex-crdt rev `91a2b47` to the release tag `v0.6.1`. 0.6 refuses to open a vault whose synced
tables break its key rule, and it offers no signature provider outside tests. So the first commit that builds against
0.6.1 has to carry three things together: the new migration that re-keys seven tables, a signature provider with the
device key, and the signatures on the wire. After that commit:

- the crate's holds and progress replace haex-vault's own parking, replay, refetch, split-row hold and progress, with
  one hold scope per extension;
- a newly linked device receives the vault's public key and its device lists before the first snapshot page, so it can
  check every change from its first sync on.

The approach and its alternatives are in [research.md](research.md).

## Technical Context

**Language/Version**: Rust 2021 (the `haex` crate in `src-tauri`), TypeScript with Vue 3 / Nuxt 4 for the interface.

**Primary Dependencies**: no new dependency.

- `haex-crdt` at git tag `v0.6.1`, feature `raw-connection`. The dev-dependency adds feature `test-support`, so tests
  keep the no-op provider.
- `secp256k1` 0.33 (present; BIP-340).
- `uuid` with feature `v5` (present).

**Storage**:

- One new migration, `0077_single_column_keys`, rebuilds seven synced tables.
- The crate's own tables replace `sync_parked_groups_no_sync` and `sync_progress_no_sync`. A one-time Rust step after
  open imports both old tables into the crate and then drops them only when unsigned legacy groups can be bound to
  this device's HLC origin. Otherwise it leaves both source tables intact.

**Testing**: `cargo test`, always run as `nix develop --command cargo …`.

- Unit tests live in `*_tests.rs` beside each module, integration tests in `src-tauri/tests/`.
- Migration tests use the table-rewind and `forget_0077` pattern in
  `src-tauri/src/identity/migrations_single_column_keys_tests.rs`.
- The real old vault in `tests/fixtures/pre_rename_vault/` checks the upgrade.
- Sync between two stores runs through the existing `Inbox`/`Outbox` harness.

**Target Platform**: Linux, macOS, Windows, Android. iOS deferred.

**Project Type**: desktop and mobile app (Tauri 2 with a Nuxt interface).

**Performance Goals**:

- Signing must not slow a typical write noticeably: one BIP-340 signature per column, about 50 µs each.
- The first open after the update signs the whole vault once. The crate does that in committed batches of 500 rows.

**Constraints**:

- No wire compatibility with older haex-vault builds (spec, Assumptions).
- The operator's existing vaults keep every value (SC-001).
- Migrations are frozen: a changed migration fails with `MigrationContentDrift`.
- Files stay under 500 lines, and test code lives in separate files.

**Scale/Scope**:

- Seven re-keyed tables, with about 40 production statements and 60 test statements to adapt.
- About 14 files of the park system are removed.
- About 12 modules are new or rewritten.

## Constitution Check

_GATE: Must pass before Phase 0 research. Re-check after Phase 1 design._

Spec Kit constitution (`.specify/memory/constitution.md`) and the spaex constitution (`.spaex/constitution.md`):

| Principle                                         | Result                                                                                                                  |
| ------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| I. No secrets in git                              | Pass. The device key stays in `device_keys_no_sync`. Tests generate their keys at run time.                             |
| II. No local absolute paths in versioned config   | Pass. The crate is referenced by its repository URL and tag.                                                            |
| III. Project identity device-independent          | Pass. Not touched.                                                                                                      |
| IV. Cross-repo references pin immutable revisions | Pass, see the note below the table.                                                                                     |
| V. External sources opt-in                        | Pass. No harness source added.                                                                                          |
| VI. Self-modifying instructions review-gated      | Pass. No instruction file changes.                                                                                      |
| VII. Relay unavailability never blocks local work | Pass. Signing and holds work locally, nothing waits for a relay.                                                        |
| VIII. No concealment instructions                 | Pass.                                                                                                                   |
| spaex: tests in separate files, files ≤ 500 lines | Pass by design. Every new module gets its own `*_tests.rs`. `inbound.rs` (449 lines) shrinks once the park code leaves. |
| spaex: no squash merge, Conventional Commits      | Pass. One PR, merged with a merge commit. The commits keep the order of the parts.                                      |

**Note on IV.** The rule governs harness content. The crate is a build dependency, pinned by a release tag as the
operator decided. `Cargo.lock` records the full commit SHA of that tag.

## Reuse

### Reused as it is

**From haex-crdt:**

- `haex_crdt::derived_id` and the SQL function `crdt_derived_id` (crate `src/derived_id.rs`, spec 005) compute every
  derived key, in the migration and at run time.
- The crate's holds and progress, from crate `src/crdt/hold/mod.rs` and `src/database/held.rs`:
  - `HoldPolicy`, `Hold` and `HoldLimits` (default 256 MiB per scope);
  - `Database::retry_held`, `held_groups` and `discard_held`;
  - `progress`, `begin_pull` and `finish_pull`;
  - `import_held` and `import_progress`.
- The crate re-signs a table that a migration rebuilt, and gives a former key column the HLC of its row (spec 005
  FR-008). The migration therefore copies rows with their HLCs and signs nothing itself.

**From haex-vault:**

- `sync/signing.rs:73-93` (`sign`, `verify`) and `xonly_public_key` (:96) make the column signature, with a new
  `Domain`. `sign` is `schnorr::sign_with_aux_rand` over `SHA-256(tag‖bytes)`.
- `sync/keys.rs:100-156` (`load_device_keys`, `ensure_device_keys`) provides the device key. The bootstrap hook now
  calls it.
- `sync/device_list.rs` (`StoredList::check`, `valid_lists`, `effective`, `effective_devices`; :202-252, :276, :405)
  gives the signers a device trusts. The same code checks the lists a host sends before the snapshot.
- `sync/inbound_removal.rs:19-46` (`removal_limits`, `is_removed_at`) gives a removed device's limit. The provider
  uses it now.
- `extensions/registry/status.rs:100-140` (`mark_parked_limit`) and its display (see UI Building Blocks).
- `extensions/registry/purge.rs:74-125`, the purge run. It now calls `discard_held` instead of `park::discard`.
- `identity/migrations_tests.rs:38-118`, the migration test helpers, and the old vault in
  `tests/fixtures/pre_rename_vault/`.
- The diagnostic log (`diagnostic_log/`, spec 098) receives the security events, through `log::warn!` with its own
  target.

### Extended

- **`HaexBootstrap::bootstrap`** (`identity/bootstrap.rs:52-119`) loads or creates the device key in the hook's
  transaction and loads the trusted signers, both into the provider (FR-015).
  - Callers: `instances/vault_config.rs:32`.
  - The link configs in `instances/link_vault.rs:174-176` and :198-201 build their own `HaexBootstrap`, so they get
    the same.
- **`DeviceSigner`** (`sync/column_signer.rs`) and **`Domain`** (`sync/signing.rs`) get the format `0x02` and the tag
  `ColumnAttestation` (US4, research R12). Callers: only the crate, through `SignatureProvider`.
- **`vault_config`** (`instances/vault_config.rs:22-39`) sets the real provider, the hold policy and the default hold
  limits instead of `NoopSignatureProvider`.
  - Callers: `instances/create.rs:177`, `instances/open.rs`, `instances/link_vault.rs`.
  - The test configs keep the no-op provider through the dev-dependency feature: `passwords/test_support.rs:6` and
    `adapters/cli_delegate/approval_bridge_tests.rs:6,37`.
- **The wire `Change`** (`sync/change.rs:28-97`) carries `sig` and `delivered_at` instead of dropping them.
  - Callers: every writer and reader of pages: `outbound.rs`, `inbound.rs`, `link/host/transfer.rs`, `link/join.rs`.
- **`PROTOCOL_VERSION`** (`sync/wire.rs:35`) goes from 2 to 3. The handshake compares it (`handshake.rs:99-108`).
- **The scan cursor, `wanted` and `Outbox::new`** (`sync/outbound.rs:93-140`) order, page and filter by
  `ColumnChange::delivery_hlc()`.
- **`LinkMessage`** (`sync/link/wire.rs:51-128`) gets a new variant `Trust { vault_pubkey, lists }`. It is appended
  after `ResumeAccept`, so the existing variant indices stay.
  - Sent or checked in: `link/host.rs:168-185`, `link/join.rs:135-169`, `link/resume_host.rs:299-310`,
    `link/resume_join.rs:87-111`.
- **The extension SQL authorizer** (`extensions/sql/authorizer.rs:48`, `extensions/sql/mod.rs:182`) allows
  `crdt_derived_id`.
- **The production SQL of the seven tables.** Reads, updates and deletes keep their `WHERE` clauses on the natural
  key. Every insert sets the derived key (FR-005).
  - `storage/preferences.rs:91-181`, `storage/maintenance.rs:70,139`
  - `sync/content_keys.rs:182`, `sync/envelopes.rs:81`, `sync/content_keys/stored.rs:94-182`
  - `passwords/pass/store.rs:298-459`, `passwords/snapshots_pass.rs:65-164`, `passwords/copy.rs:141-241`,
    `passwords/items/create.rs:108`, `passwords/groups.rs:36-370`, `passwords/trash.rs:56-365`,
    `passwords/import/apply/entries.rs:154`
  - `contacts/phone/store.rs:311-355`
  - `extensions/kv.rs:66-207`, `extensions/registry/purge.rs:93`
  - `chat/model_checks/store.rs:191-269`
- **The two removed crate errors** leave `error.rs:71-75`, `error/conversions.rs:18-23` and
  `src/components/onboarding/UnlockSheet.vue:103-104` (FR-018).

### New

- **`sync/row_ids.rs`**: the namespace of haex-vault's derived keys, and `row_id(table, values)`. No existing helper
  fits: `contacts/ids.rs` and `passwords/ids.rs` hash joined strings, which the SQL function does not reproduce.
- **`identity/migrations_single_column_keys.rs`**: migration `0077_single_column_keys`.
- **`sync/column_signer.rs`** (with `column_signer/signers.rs`): `DeviceSigner`, the `SignatureProvider`. Nothing like
  it exists. It builds on `signing.rs` and `device_list.rs`.
- **`sync/hold_policy.rs`**: `ExtensionHolds`, the `HoldPolicy`. It takes over two parts of the park system:
  - the decisions of `inbound_park.rs:116-200`;
  - the reads of local state of `inbound_park_context.rs:71-174`.

  The storage, replay, refetch and progress parts leave.

- **`sync/legacy_park_import.rs`**: the one-time import of parked groups and progress (FR-011). It signs only unsigned
  changes whose HLC origin is this device. A foreign or malformed unsigned origin aborts the import before the old
  tables or crate progress are changed.
- **`sync/security_log.rs`**: logs a refused change as a security event (FR-017).

### Removed (FR-006, SC-005)

- `sync/inbound_park.rs`, `inbound_park_context.rs`, `inbound_park_replay.rs`, `inbound_park_refetch.rs`,
  `inbound_receive_park.rs`, `inbound_hold.rs` and `sync/progress.rs`, each with its tests.
- The progress and refetch parts of `sync/replica.rs`.
- The `Inbox` fields `held`, `full_prefixes`, `waiting`, `blocked`, `park_limit`, `refetch` and `stored_bytes`.

## UI Building Blocks

No screen, dialog or control is added or changed.

**Reused as it is**

- The status "parked limit" of an extension:
  - shown by `src/components/settings/extensions/ExtensionDetailView.vue:22-39,97`;
  - text from `src/lib/extensions/apps.ts:33-41` and `src/i18n/locales/{de,en}.json:3754`.

  The backend sets the same status, but now from the crate's refusal `RefusalReason::Limit` instead of from its own
  count.

- The hint `settings.extensions.deviceBehind` in the same view, for groups held for a fresh copy.

**Extended**: none.

**New**: none.

The removed crate errors take two `case` lines out of `UnlockSheet.vue:103-104`. No interface goes away with them.

## Design

### Order of the work

The operator decided the order re-key, holds, signatures. The pin forces one deviation, which this review has to
accept:

1. **Foundation: one commit that builds against 0.6.1.** Without the migration no vault opens. Without the provider and
   the wire signatures nothing syncs. The commit therefore contains:
   - the pin and the API changes of 0.6;
   - the re-key migration (US1);
   - the device-key provider, with verification against the device lists (most of US3);
   - signatures and delivery stamps on the wire, and ordering by delivery stamp.

   haex-vault's park system stays in place in this commit. The crate's report feeds it.

2. **US1:** runtime inserts with derived keys, the tests of convergence, and the key rule for extension tables.
3. **US2:** the crate's holds and progress replace the park system, including the one-time import.
4. **US3:** the link trust anchor, the retry when a new device list arrives, security events, removed devices.

### Derived keys (US1)

- **Namespace.** haex-vault has one namespace, and the table name is always the first value:
  `crdt_derived_id('<NS>', 'preferences', vault_device_uuid, key)`. Values keep their SQLite types. `key_id` and
  `recipient` of `vault_key_envelopes` are BLOBs.
- **Migration `0077_single_column_keys`** rebuilds each table in four steps:
  1. `CREATE TABLE <t>_new (id TEXT PRIMARY KEY NOT NULL, <old columns>, UNIQUE (<old key>))`
  2. `INSERT … SELECT crdt_derived_id(…), <columns>, haex_hlc_no_sync, haex_column_hlcs_no_sync FROM <t>`
  3. `DROP TABLE <t>`
  4. `ALTER TABLE <t>_new RENAME TO <t>`, then the old indexes again.

  Foreign keys stay on their columns. `HAEX_TRIGGER_VERSION` goes from 47 to 48.

- **Signatures are not copied.** The row key changes, so every old signature is void. The crate signs the rebuilt
  table on that open.
- **Old delete markers** of these tables keep the old row key. A device that had not received such a delete before its
  update may send the row again. Quickstart therefore asks to sync every device before the update (research R4).

### Signatures (Foundation, US3)

- **Signature bytes:** `0x01 ‖ x-only device pubkey (32 bytes) ‖ BIP-340 signature (64 bytes)`, over
  `SHA-256("haex-column/v1" ‖ preimage)`. The crate stores them as hex. The signer has to be in the bytes, because
  `verify_column` gets no signer (contracts/column-signature.md).
- **`DeviceSigner`** holds the own key, which the bootstrap hook sets. It also holds the trusted signers: the devices
  of the effective device list, each removed device with its `limit_hlc`, and the own key.
- **`verify_column`** answers:
  - `UnknownSigner` for a key it does not know;
  - `Invalid` for a bad signature, or for a change of a removed device whose HLC is beyond its limit (the HLC is the
    fourth part of the preimage);
  - `Valid` otherwise.
- **New device lists.** The signers are reloaded after every apply or local write that changes `device_lists`. Then
  `retry_held` runs.
- **A link.** Right after `Decision{accepted}`, the host sends `Trust { vault_pubkey, lists }`; on resume, it sends it
  after `ResumeAccept`. The joiner checks every list with `StoredList::check` against that key and loads the signers
  before the first page (contracts/link-trust.md).
- **An admitted copy** already holds the lists in its own file.

### Attested columns (US4, research R12)

- **`sign_column`** reads the HLC from the preimage (`preimage_hlc`, already used by `verify_column`). Its own origin
  stays `0x01`; another known device's origin gets `0x02 ‖ pubkey ‖ sig` over
  `SHA-256("haex-column-attest/v1" ‖ preimage)`. An origin that cannot be bound to a device is an error, not a reason to
  fall back to `0x01`. A preimage with no readable HLC is an error, so nothing is signed.
- **`verify_column`** branches on the version byte. `0x01` keeps the binding of signer and origin. For `0x02`, the
  vouching signer must be a trusted, non-removed device and the author must be on the effective list. The author must
  differ from the vouching signer; if the author was removed, its HLC must be at or before that author's removal limit.
  The signature must verify under the attestation tag. An unknown signer or author still gives `UnknownSigner`, so the
  group waits for a list.
- **Repair.** `haex-crdt` gets `Database::resign_rejected_once(key)` (its spec 010), but the provider must mark a column
  repairable only when this device is still trusted and not removed, the column has a well-formed `0x01` signature
  made by this device, that signature verifies over the exact preimage under the original column domain, and the known
  HLC author differs from this device. If the author was removed, its HLC must be at or before its removal limit. The
  crate must not treat every `Invalid` signature as repairable: that would vouch for corrupted, missing, unknown-signer,
  or other-device signatures. Repair runs in resumable batches and queues only those columns for resend. haex-vault
  calls it once after the open, when the signers are loaded, with the key `attested-columns-1`, and bumps its tag after
  the crate releases it. A removed local signer or a value from a removed author beyond its limit is not repaired.
- **Order.** The provider change comes first and fixes new writes and links whose snapshots have no eligible unrepaired
  signatures. It does not repair the 0x01 foreign-author signatures already stored by affected vaults; their link can
  continue to refuse those columns until the later crate release runs the repair. Neither change needs a migration.
- **Link.** No change in the link code: the snapshot verifies by the same provider (FR-023). The trust frame that
  stores the lists (another change of spec 118) keeps a new device from depending on one group for a list.

### Holds (US2)

- **Scope.** `ExtensionHolds::scope(table)` is the extension prefix of an extension table, and `None` otherwise.
- **Reasons.** `ExtensionHolds::hold` answers:
  - `Reason("awaiting_purge")` while the data deletion of the prefix is not cleared up;
  - `Reason("dev_version")` while a dev extension owns the prefix;
  - `Refetch` when the extension is settled here, yet a table or column the group writes is missing. This is today's
    `outdated_origin`.

  In every other case of a missing table or column, the crate holds the group under its own reason. The same goes for
  a group behind an earlier held group of its scope.

- **Data deletion.** A change older than the data deletion of its prefix is dropped before the apply, as today. The
  purge calls `discard_held(prefix, purge_hlc)`.
- **Limit.** A group the crate refuses with `RefusalReason::Limit` marks its extension "parked limit".
- **Progress.** Pulls ask from `begin_pull()` and end with `finish_pull(&served)`. The control stream sends
  `progress()`.
- **Import after open (research R7).** It reads the parked groups and progress. If every unsigned change has this
  device's HLC origin, it signs those changes, imports groups and progress, and drops both old tables. A foreign or
  malformed unsigned origin aborts before any import or table drop, preserving the legacy rows.

## Project Structure

### Documentation (this feature)

```text
specs/118-adopt-haex-crdt-0.6/
├── spec.md
├── plan.md              # this file
├── research.md          # decisions R1–R9
├── data-model.md        # re-keyed tables, provider state, held groups
├── quickstart.md        # how to validate on real vaults
├── contracts/
│   ├── column-signature.md
│   ├── wire-change.md
│   └── link-trust.md
├── checklists/requirements.md
└── tasks.md             # $speckit-tasks
```

### Source Code (repository root)

```text
src-tauri/
├── Cargo.toml                               # haex-crdt tag v0.6.1
├── src/identity/
│   ├── bootstrap.rs                         # device key and signers in the hook
│   ├── migrations.rs                        # registers 0077, trigger version 48
│   └── migrations_single_column_keys.rs     # new
├── src/instances/vault_config.rs            # provider, hold policy, limits
├── src/sync/
│   ├── row_ids.rs                           # new
│   ├── column_signer.rs, column_signer/     # new
│   ├── hold_policy.rs                       # new
│   ├── legacy_park_import.rs                # new
│   ├── security_log.rs                      # new
│   ├── change.rs, wire.rs, outbound.rs      # sig, delivery stamp, order
│   ├── inbound.rs, replica.rs, session.rs   # crate holds and progress
│   ├── link/{wire,host,join,resume_host,resume_join}.rs  # Trust message
│   └── inbound_park*.rs, inbound_hold.rs, progress.rs     # removed
├── src/extensions/sql/{authorizer,mod}.rs   # crdt_derived_id allowed
└── tests/                                   # migration, sync, link tests
src/components/onboarding/UnlockSheet.vue    # two removed error cases
```

**Structure Decision**: the existing layout of the `haex` crate. New modules sit beside the code they replace.

## Complexity Tracking

**The Foundation commit spans all three parts.**

- Why needed: 0.6.1 opens no vault without the re-key, and syncs nothing without a provider and wire signatures.
- Simpler alternative rejected: re-keying on the old pin would need a UUID v5 in SQL, which only 0.6.1 has. A
  temporary no-op provider exists only in tests.

**The park system stays for one commit beside 0.6.**

- Why needed: replacing it in the same commit as the pin would make that commit too large to review and to bisect.
- Simpler alternative rejected: removing it first would leave the old pin without holds.
