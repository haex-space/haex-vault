---
description: 'Task list for adopting haex-crdt 0.6 (spec 118)'
---

# Tasks: Adopt haex-crdt 0.6

**Input**: Design documents from `specs/118-adopt-haex-crdt-0.6/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Included. The success criteria SC-001 to SC-005 are tests, and the repository writes the test before the
code. Every test task comes before the task that makes it pass.

**Organization**: The Foundation phase is the one commit that builds against 0.6.1 (plan, "Order of the work"). It
carries the pin, the re-key migration, the provider and the wire signatures. The story phases then follow in the order
US1, US2, US3.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no open dependency)
- **[Story]**: the user story of the spec (US1 to US3); setup, foundation and polish tasks carry none

## Notes for every task

- **Start every search with graphify** (`graphify query "<purpose>"` on `graphify-out/`), grep only to follow up.
- **Rust tests live in `*_tests.rs` beside the module**, declared with `#[cfg(test)] #[path = "x_tests.rs"] mod tests;`,
  never inline.
- **Build and test** with `nix develop --command cargo …` inside the memory scope of
  spec 117 (`systemd-run --user --scope -p MemoryMax=10G`, `-j 1`). Run only the targets you touched until the Polish
  phase.
- **Migrations are frozen.** Never edit a registered migration; `0077` is new.
- **No path of a person's machine in any committed file**; imports at the top; files below 500 lines.
- **Commits**: Conventional Commits in English, no trailer naming an assistant. Run prettier on every touched md/json.

---

## Phase 1: Setup

**Purpose**: the pin and the API changes of 0.6 that every later task compiles against.

- [x] T001 Pin
      `haex-crdt = { git = "https://github.com/haexmas/haex-crdt", tag = "v0.6.1", features = ["raw-connection"] }` and
      add the dev-dependency feature `test-support` in `src-tauri/Cargo.toml`; update the comment above the pin;
      `cargo update -p haex-crdt` so `src-tauri/Cargo.lock` records the tag's SHA
      `782826fe27474d867c9d9afdbea1b6c95013a1f1`. Moved to `v0.6.2` (SHA `d6429bc3d8029c6221c18335a3e239f1d37ae008`):
      0.6.1 copied the pending signatures before every statement, so the first contacts run of 2000 contacts took 189 s
      instead of under 60 s (haex-crdt spec 006). Moved to `v0.6.3` (SHA `fac8918dffcd87518f53f5e40e3402995838ee7e`):
      0.6.2 left a renamed column's values under the old name (haex-crdt spec 007)
- [x] T002 Remove the mappings of `Error::SignatureVerificationFailed` and `UnexpectedSignatureUnderNoop` in
      `src-tauri/src/error.rs` and `src-tauri/src/error/conversions.rs`, and their two `case` lines in
      `src/components/onboarding/UnlockSheet.vue` (FR-018)
- [x] T003 Adapt every use of the removed report fields (`skipped_unknown_table`, `skipped_unknown_column`,
      `SkipReason::MissingTable`, `UnknownColumn`) to `ApplyOutcome::groups` and its counters, keeping today's park
      decisions fed from the crate's report, in `src-tauri/src/sync/inbound.rs` and the park modules it calls
- [x] T004 Add `hold_limits: HoldLimits::default()` and `hold_policy: None` to every `DatabaseConfig` literal
      (`src-tauri/src/instances/vault_config.rs`, `src-tauri/src/passwords/test_support.rs`,
      `src-tauri/src/adapters/cli_delegate/approval_bridge_tests.rs` and any other the compiler names)

---

## Phase 2: Foundational (one commit, builds against 0.6.1)

**Purpose**: a vault opens under 0.6.1, every column is signed with the device key, and two devices sync with verified
changes. The park system stays in place.

### Tests first

- [x] T005 [P] Test in `src-tauri/src/sync/row_ids_tests.rs`: `row_id("preferences", …)` equals
      `SELECT crdt_derived_id(<NS>, 'preferences', …)` on a crate connection, for TEXT and BLOB values; a pinned vector
      for one row of each of the seven tables
- [x] T006 [P] Migration test in `src-tauri/src/identity/migrations_single_column_keys_tests.rs`: build a current vault,
      take the seven tables back to their columns before 0077 through the raw connection, delete the journal row of 0077
      and open again; rows keep every value and `haex_hlc_no_sync`; each row gets the id `row_id` computes; each table
      is keyed by `id`; the old indexes exist again. (A truncated migration set cannot build the old vault: 0.6.1
      refuses its composite keys at open.)
- [x] T007 [P] Contract tests for `contracts/column-signature.md` in `src-tauri/src/sync/column_signer_tests.rs`: bytes
      are `0x01 ‖ xonly(32) ‖ sig(64)` as lowercase hex in a JSON string; every row of the verdict table (not a string,
      not hex, wrong length, unknown version → `Invalid`; unknown key → `UnknownSigner`; removed device beyond
      `limit_hlc` → `Invalid`, at or below → `Valid`; bad signature → `Invalid`; own key → `Valid`)
- [x] T008 [P] Test in `src-tauri/src/identity/bootstrap_tests.rs`: a fresh vault creates the device key inside the
      hook's transaction and the first open signs with it; an open that fails after the hook stores neither key nor
      signed value (FR-015)
- [x] T009 [P] Wire test in `src-tauri/src/sync/change_tests.rs`: `Change` round-trips `sig` and `delivered_at`; a page
      is ordered and cut by `delivery_hlc()`; `PROTOCOL_VERSION` is 3 and a protocol-2 handshake is refused
      (`contracts/wire-change.md`)

### Implementation

- [x] T010 [P] Create `src-tauri/src/sync/row_ids.rs`: the fixed namespace UUID `ROW_ID_NAMESPACE` and
      `row_id(table: &str, values: &[Value]) -> Result<String>` over `haex_crdt::derived_id`, table name as first value;
      register in `src-tauri/src/sync/mod.rs` (research R2)
- [x] T011 Create `src-tauri/src/identity/migrations_single_column_keys.rs` with migration `0077_single_column_keys`:
      per table `CREATE TABLE <t>_new (id TEXT PRIMARY KEY NOT NULL, <old columns>, UNIQUE (<old key>))`,
      `INSERT … SELECT crdt_derived_id('<NS>', '<t>', <old key>), …, haex_hlc_no_sync, haex_column_hlcs_no_sync FROM <t>`,
      `DROP TABLE <t>`, `ALTER TABLE <t>_new RENAME TO <t>`, old indexes again (`idx_preferences_key`,
      `idx_pw_group_items_group`, the `parent_id` index of pass details), statements split by
      `--> statement-breakpoint`, foreign keys kept per data-model.md; register it and raise `HAEX_TRIGGER_VERSION` from
      47 to 48 in `src-tauri/src/identity/migrations.rs` (depends on T010 for the namespace literal)
- [x] T012 Set the derived key on every insert of the seven tables, keeping every `WHERE` on the natural key (FR-005),
      in `src-tauri/src/storage/preferences.rs`, `storage/maintenance.rs`, `sync/content_keys.rs`, `sync/envelopes.rs`,
      `sync/content_keys/stored.rs`, `passwords/pass/store.rs`, `passwords/snapshots_pass.rs`, `passwords/copy.rs`,
      `passwords/items/create.rs`, `passwords/groups.rs`, `passwords/trash.rs`, `passwords/import/apply/entries.rs`,
      `contacts/phone/store.rs`, `extensions/kv.rs`, `extensions/registry/purge.rs`, `chat/model_checks/store.rs`; adapt
      the test inserts the compiler or the tests name
- [x] T013 Add `Domain::Column` with tag `haex-column/v1` to `src-tauri/src/sync/signing.rs`
- [x] T014 Create `src-tauri/src/sync/column_signer.rs` and `src-tauri/src/sync/column_signer/signers.rs`:
      `DeviceSigner` implements `SignatureProvider`; shared state (`Arc<RwLock<…>>`) with the own key and
      `signers: HashMap<XOnlyPublicKey, Trusted | Removed { limit_hlc }>`; `sign_column` per
      `contracts/column-signature.md`; `verify_column` reads the HLC as the fourth length-prefixed field of the preimage
      and compares with `haex_crdt::compare_hlc_strings`; `load_signers(tx)` builds the map from the effective device
      list (`sync/device_list.rs`), the removal limits (`sync/inbound_removal.rs:19-46`) and the own key, and replaces
      it whole (depends on T013)
- [x] T015 Extend `HaexBootstrap::bootstrap` in `src-tauri/src/identity/bootstrap.rs` to call
      `ensure_device_keys(tx, …)` (`sync/keys.rs:132`) and hand the key and `load_signers(tx)` to its `DeviceSigner`
      (FR-015); the link configs in `src-tauri/src/instances/link_vault.rs:174-201` share the same signer (depends on
      T014)
- [x] T016 Set `signature_provider: DeviceSigner` in `src-tauri/src/instances/vault_config.rs` instead of
      `NoopSignatureProvider`, and make the signer reachable for the sync code (`instances/create.rs`,
      `instances/open.rs`, `instances/link_vault.rs`) (depends on T015)
- [x] T017 Carry `sig` and `delivered_at` in `src-tauri/src/sync/change.rs` instead of dropping them; raise
      `PROTOCOL_VERSION` to 3 in `src-tauri/src/sync/wire.rs`; order, page and filter by `ColumnChange::delivery_hlc()`
      in `src-tauri/src/sync/outbound.rs` (scan cursor, `wanted`, `Outbox::new`) and use the delivery HLC for the
      per-origin ascending check in `src-tauri/src/sync/inbound.rs`; adapt `sync/link/host/transfer.rs` and
      `sync/link/join.rs`
- [x] T018a Remove the upgrade tests that open a vault from a truncated migration set (`migration_source_before`,
      `source_without`), which 0.6.1 refuses to open, and keep the fresh-vault tests of the same files; drop
      `tests/vault_upgrade.rs` and the test modules left empty (decision of 2026-12-09)
- [x] T018 Run the old-vault fixture `src-tauri/tests/pre_rename_vault.rs` and the existing sync and link tests against
      the new pin; fix what they find; commit the Foundation as one commit
      `feat(sync)!: adopt haex-crdt 0.6.2 with derived keys and device signatures` with a `BREAKING CHANGE:` footer
      (protocol 3)

**Checkpoint**: an old vault opens, every value is signed with the device key, two devices sync both ways.

**Deviation from the plan**: once every value is signed, a new device knows no signer of its snapshot, and two devices
accept each other's changes only through their device lists. So the signer reload and the link's `Trust` message (T035,
T037–T040) moved into the Foundation commit; without them a link holds every page. The sync unit tests sign with a
shared `TestSigner` registry (`sync/test_support.rs`), and `DeviceSigner` has tests of its own. Genesis now learns from
the bootstrap whether the device key was created on this open (copy detection, spec 024).

Every local writer of `device_lists` (admission, genesis, removal, pushed lists, link host and joiner) stores through
`column_signer::write_and_reload`, which reloads the signers once the write commits; before, a main device held the
changes of a device it had just admitted. The integration tests that sync two vaults opened apart sign through
`tests/common/test_signers.rs`, as the unit tests do.

The vault-sdk test vector `good-notes-like.xt` keys a table by `PRIMARY KEY(note_id, tag)`, which 0.6 refuses. Its
SOURCE.md forbids editing the copy, so the nine tests that install it (bridge dispatch 1, protocol handler 6, registry
start 2) are `#[ignore]` with that reason until vault-sdk ships the vector with an `id` key.
vault-sdk#139 shipped it with an `id` key; the copy is updated and the nine tests run again.

---

## Phase 3: User Story 1 - The re-keyed tables keep every value and merge across devices (P1)

**Goal**: concurrent writes of one row on two devices merge into one row; extension tables keep the key rule.

**Independent Test**: two stores set the same vault-wide preference offline, sync, and hold one row with the newer value
and nothing held.

- [x] T019 [P] [US1] Two-store test in `src-tauri/tests/sync_derived_keys.rs`: concurrent writes of one preference, one
      `extension_kv` key and one `model_checks` row converge to one row each, no group held (SC-002, US1 scenario 3)
- [x] T020 [P] [US1] Test in `src-tauri/src/extensions/migrations_key_rule_tests.rs` (beside the extension migration
      runner): an extension migration that creates a synced table with a composite or nullable key is refused with an
      error naming the table and changes nothing; a migration that calls `crdt_derived_id` succeeds (FR-005a)
- [x] T021 [US1] Allow `crdt_derived_id` in `src-tauri/src/extensions/sql/authorizer.rs:48` and
      `src-tauri/src/extensions/sql/mod.rs:182`
- [x] T022 [US1] Map the crate's `CrdtSetupError::PrimaryKey*` to an extension migration error that names the table,
      where extension migrations run (research R10)
- [x] T023 [US1] Make T019 and T020 pass; commit
      `feat(sync): converge re-keyed rows and refuse extension tables that break the key rule`

**Deviation**: T019 runs as a two-device unit test in `src-tauri/src/sync/row_ids_merge_tests.rs` on the shared sync
test harness, each table written through the app's own insert (`extensions::kv::SYNCED_INSERT`,
`model_checks::store::write_row`); T020 lives in `src-tauri/src/extensions/sql/migrate_key_rule_tests.rs`, beside the
migration runner.

**Checkpoint**: US1 acceptance scenarios 1–4 hold.

---

## Phase 4: User Story 2 - Extension data waits as before, kept by the crate (P1)

**Goal**: the crate's holds and progress replace the park system; one hold scope per extension.

**Independent Test**: every outcome of today's park tests is reached with the crate's holds (SC-004).

- [x] T024 [P] [US2] Port the outcomes of the park tests (missing table, missing column, waiting behind an earlier group
      of the extension, `awaiting_purge`, `dev_version`, refetch of an outdated origin, limit → `parked_limit`, discard
      on "delete data") to `src-tauri/src/sync/hold_policy_tests.rs` and the two-store harness, before removing the old
      tests; among them the five park tests the Foundation marks `#[ignore]` (`inbound_park_split_tests.rs`,
      `inbound_park_schema_change_tests.rs`), whose groups 0.6.1 already holds itself
- [x] T025 [P] [US2] Test in `src-tauri/src/sync/legacy_park_import_tests.rs`: a vault with rows in
      `sync_parked_groups_no_sync` and `sync_progress_no_sync` opens, the crate holds every group with scope, reason and
      refetch flag, `progress()` equals the stored vector, both tables are gone, nothing is fetched again (US2
      scenario 5)
- [x] T026 [US2] Create `src-tauri/src/sync/hold_policy.rs`: `ExtensionHolds` implements `HoldPolicy`; `scope(table)` is
      the extension prefix or `None`; `hold` answers `Reason("awaiting_purge")`, `Reason("dev_version")`, `Refetch` for
      an outdated origin, otherwise `None`; takes over the decisions of `sync/inbound_park.rs:116-200` and the
      local-state reads of `sync/inbound_park_context.rs:71-174` (research R8)
- [x] T027 [US2] Set `hold_policy: Some(ExtensionHolds)` in `src-tauri/src/instances/vault_config.rs`
- [x] T028 [US2] Rewrite `Inbox::receive` in `src-tauri/src/sync/inbound.rs` to hand every change to the crate's apply:
      drop groups older than the prefix's `purge_hlc` before the apply, keep the unknown non-extension table check, mark
      `parked_limit` (`extensions/registry/status.rs:100-140`) on `RefusalReason::Limit`, remove the `Inbox` fields
      `held`, `full_prefixes`, `waiting`, `blocked`, `park_limit`, `refetch`, `stored_bytes`
- [x] T029 [US2] Pulls ask from `begin_pull()` and end with `finish_pull(&served)`; the control stream sends
      `progress()`; remove the progress and refetch parts of `src-tauri/src/sync/replica.rs` and adapt
      `src-tauri/src/sync/session.rs`
- [x] T030 [US2] The purge run in `src-tauri/src/extensions/registry/purge.rs:74-125` calls
      `discard_held(prefix, purge_hlc)` instead of `park::discard` (FR-010)
- [x] T031 [US2] Create `src-tauri/src/sync/legacy_park_import.rs`: after `Database::open`, import parked groups only
      when each unsigned change's HLC origin matches this device. Preserve both old tables and do not import progress
      if any unsigned group has a foreign or malformed origin; call from `instances/open.rs` (research R7, FR-011).
- [x] T032 [US2] Remove `sync/inbound_park.rs`, `inbound_park_context.rs`, `inbound_park_replay.rs`,
      `inbound_park_refetch.rs`, `inbound_receive_park.rs`, `inbound_hold.rs`, `sync/progress.rs` with their tests; drop
      the two tables from `DEVICE_TABLES` and the "sync-state" entry of `src-tauri/src/local_data/registry.rs` (SC-005)
- [x] T033 [US2] Make T024 and T025 pass; commit
      `refactor(sync)!: hold remote changes with the crate instead of parking them`

**Deviation**:

- T024 lives in `src-tauri/src/sync/hold_policy_tests.rs` (helpers) with the cases split over
  `hold_policy_{missing,outdated,limit,removal,scope}_tests.rs`, each registered with `#[path]` below it, to keep every
  file under 500 lines. The five formerly ignored park tests are the split-row cases in `hold_policy_missing_tests.rs`
  and the same-pull migration case in `hold_policy_outdated_tests.rs`.
- T027: the config field is an `Arc<dyn HoldPolicy>` (`ExtensionHolds::new(signer)`), not an `Option`.
- T028: the registry-boundary steps (`inbound/steps.rs`) replace the old `Noted` bookkeeping; the `limited` set of
  prefixes replaces `full_prefixes`; `Received.stored_bytes` replaces `Inbox::stored_bytes`. The crate retries held
  groups after a pull (`inbound/retry.rs`), so the tables of a released group inside an apply step are approximated by
  the step's own tables; the retry at the end of the pull reports them exactly.
- T029: `session.rs` calls `begin_pull` itself and no longer lowers the vector for refetch groups when it decides
  whether a pull has more; the own-progress overlay (`newest_own_cell`) stays in `replica.rs`.
- T030: `discard_held` runs before the purge write, so a retry the write triggers cannot release a group of the data
  being deleted.
- T032: `sync/progress.rs` stays as a slim file (52 lines): it keeps the vector comparison the session needs
  (`is_beyond`, `has_more`, `raise`); the stored vector is the crate's `progress()`.
- T032: the migrations still create the two old tables, because a vault written by an older version carries rows in
  them; `identity/migrations_local_data_tests.rs` therefore exempts them from "every device-local table has a kind"
  (`LEGACY_PARK_TABLES`), as `legacy_park_import` drops them right after the vault opens.
- `inbound_steps_and_closing_tests.rs`: after a close between steps the crate keeps the progress of the steps already
  applied (it raises progress in the transaction that keeps the data); the old test expected the progress unchanged.
- Crate behaviour found while porting: after `ALTER TABLE ... RENAME COLUMN` haex-crdt 0.6.2 left each cell's HLC and
  signature under the old column name, so a value written before the rename reached a peer only once it was written
  again. Fixed in haex-crdt 0.6.3 (its spec 007), now pinned: the two strict rename tests in
  `sync/hold_policy_outdated_tests.rs` run without `#[ignore]`.
- T033: the commit is left to the lead.

**Checkpoint**: US2 acceptance scenarios 1–5 hold; no park code is left.

---

## Phase 5: User Story 3 - Only changes signed by a device of the vault apply (P1)

**Goal**: forged changes are refused and logged; unknown signers wait until a device list names them; a new device
trusts the vault from the link code on.

**Independent Test**: a forged change in a batch is refused and logged, the rest applies; a link verifies every snapshot
page and holds nothing at the end.

- [x] T034 [P] [US3] Two-store tests in `src-tauri/tests/sync_signatures.rs`: a change with a wrong, stripped or foreign
      signature is refused, a `haex-security` warning names the sending device, the other groups of the batch apply
      (SC-003); a removed device's change after its `limit_hlc` is refused, one before applies; a change of a device not
      yet on a list waits and applies once the list arrives
- [x] T035 [P] [US3] Link tests in `src-tauri/src/sync/link/trust_tests.rs` (or beside the link tests): the joiner
      receives `Trust` after `Decision{accepted}` and after `ResumeAccept`, refuses a link with no valid list
      (`Abort(Incompatible)`), refuses a snapshot whose vault key differs, and ends a link with every page verified and
      nothing held (`contracts/link-trust.md`)
- [x] T036 [US3] Create `src-tauri/src/sync/security_log.rs`: on `RefusalReason::Signature`,
      `log::warn!(target: "haex-security", "sync: refused change group {origin} {hlc} from device {peer}")`; call it
      from `src-tauri/src/sync/inbound.rs` for each refused group (FR-017, research R11)
- [x] T037 [US3] After every apply or local write that changes `device_lists` (`src-tauri/src/sync/session.rs:369-371`
      and the local device-list writers), reload the signers and call `retry_held` (FR-014)
- [x] T038 [US3] Append `LinkMessage::Trust { vault_pubkey: [u8; 32], lists: Vec<StoredList> }` after `ResumeAccept` in
      `src-tauri/src/sync/link/wire.rs`
- [x] T039 [US3] Host sends `Trust` after `Decision{accepted}` in `src-tauri/src/sync/link/host.rs:168-185` and after
      `ResumeAccept` in `src-tauri/src/sync/link/resume_host.rs:299-310`
- [x] T040 [US3] Joiner checks every list with `StoredList::check(vault_pubkey)`, aborts on none, loads the signers
      before the first page in `src-tauri/src/sync/link/join.rs:135-169` and
      `src-tauri/src/sync/link/resume_join.rs:87-111`; `store` refuses a snapshot whose vault key differs from the
      trusted one (`join.rs:366`) (FR-016)
- [x] T041 [US3] Make T034 and T035 pass; commit
      `feat(sync)!: send the device lists before the snapshot and log refused changes`

**Deviation**:

- T034 lives in `src-tauri/src/sync/signatures_tests.rs`, a unit test module: it reads the captured log through
  `crate::test_log`, which an integration test cannot reach. A change signed with a valid key of another vault is not
  refused but held: the store cannot tell that key from a device whose list has not arrived yet (FR-014), so it waits in
  the hold scope and never applies unless a list names it. A removed device's change beyond its `limit_hlc` is rejected
  by the removal check of research R5 before the crate sees it.
- T036: `Inbox::from_device` names the sender (its device key in hex; during a link the main device's endpoint, before
  the snapshot names its device). A group refused on a retry of the held groups names no sender, since the vault does
  not keep who delivered it.

**Checkpoint**: US3 acceptance scenarios 1–6 hold.

---

## Phase 5b: Incompatible extension tables (FR-005b, US2 scenario 6)

**Goal**: an extension installed before the key rule cannot stop the vault from opening; its data stays local.

**Independent Test**: a vault with an extension table keyed by two columns opens, keeps the rows, the table is out of
the sync, and the extension starts again once a migration moved the rows into a table keyed by `id`.

- [x] T045 [P] [US2] Tests in `src-tauri/src/extensions/incompatible_tests.rs`: the vault opens and keeps the rows, the
      table has no CRDT triggers or columns and is not synced, a second open works, the extension owns an incompatible
      table; a migration that moves the rows into a table keyed by `id` with `crdt_derived_id` and drops the old one
      ends that; device-local tables and tables of other prefixes do not count
- [x] T046 [US2] Create `src-tauri/src/extensions/incompatible.rs`: `take_out_of_sync` decides with the crate's
      `setup_triggers_for_table` inside a rolled-back savepoint, drops the triggers (`drop_triggers_for_table`), the
      three CRDT columns and the table's dirty mark; `owns_one(prefix)`; call `take_out_of_sync` from the bootstrap hook
      in `src-tauri/src/identity/bootstrap.rs`
- [x] T047 [US2] In `src-tauri/src/extensions/registry/start.rs`, after the pending migrations ran, an extension that
      owns such a table gets `migration_failed` with the error `incompatible_table`; translate it in
      `src/i18n/locales/{en,de}.json`
- [x] T048 [US2] Make T045 pass; commit `feat(extensions): keep extension tables that break the key rule out of sync`

---

## Phase 6: Polish

- [x] T049 Merge `main`: #1360's serve cap (`Replica::served`, `cap_below_parked`) now comes from haex-crdt 0.6.4's
      `served_progress` (its spec 008), held groups and floors included; `without_capped_rows` stays and compares
      delivery HLCs; #1360's serve tests run against the crate's holds in
      `src-tauri/src/sync/hold_policy_serve_tests.rs` and `session_tests.rs`
- [x] T042 Full `cargo fmt --check`, `cargo clippy --all-targets` and `cargo test`; `pnpm lint` and the type check for
      the Vue change; code-checks for file size and inline tests
- [x] T043 [P] Update `CONTEXT.md` and the docs that describe parking, progress or the no-op provider; prettier on every
      touched md/json
- [x] T044 Push the branch, open the PR against `main` with a summary per part and the quickstart's manual steps,
      trigger the review

---

## Phase 7: User Story 4 - Values another device wrote reach every device (P1)

**Goal**: a column signed by a device that did not write it is signed as `0x02`, verifies on every device, and a link
delivers all of them (FR-019 to FR-023, research R12).

**Independent Test**: a vault whose store holds columns of two authors, all signed by one device, links a new device;
every column applies, nothing is refused, no `haex-security` line.

- [x] T050 [US4] Write the spec change: Decisions of 2026-12-15, user story 4, FR-019 to FR-023, SC-006, SC-007,
      research R12, contract format `0x02`, plan section; prettier on every touched md
- [ ] T051 [P] [US4] Tests in `src-tauri/src/sync/column_signer_tests.rs`: a preimage with another known device's origin
      signs as `0x02`, an own origin as `0x01`, an unbound origin or preimage without HLC is an error; `0x02` of an
      active vouching device verifies for a known active author and for a removed author only at/before that author's
      removal limit; an unknown author is `UnknownSigner`, a removed author beyond its limit is `Invalid`, a removed
      vouching device is `Invalid` whatever the HLC, and the vouching device as author is `Invalid`; a changed value is
      `Invalid`; a `0x01` foreign signer stays `Invalid`; formats never cross-verify
- [ ] T052 [US4] Add `Domain::ColumnAttestation` (`haex-column-attest/v1`) to `src-tauri/src/sync/signing.rs` with a
      test in `signing_tests.rs`; add the format byte and the two branches to `sign_column` and `verify_column` in
      `src-tauri/src/sync/column_signer.rs`; make T051 pass
- [ ] T053 [US4] After the repair in T055/T056, test in the link tests (`src-tauri/src/sync/link/`): a host store with
      columns of two authors, signed by the host, links a joiner; every valid column applies, no valid column is refused
      solely because signer and author differ (FR-023, SC-006). Also retain a test that an unrepaired affected snapshot
      may still refuse its old `0x01` foreign-author signatures
- [ ] T054 [US4] Commit `fix(sync): sign a value of another device as an attestation` and open the provider PR; it fixes
      future signatures and clean snapshots, while affected existing vaults still need T055/T056 before linking all rows
- [ ] T055 [US4] In haex-crdt (its spec 010), add `Database::resign_rejected_once(key)` with an explicit provider
      predicate for repairable values: this device must be active on the effective list, and values must have a
      well-formed `0x01` signature by the local key that verifies under the old column domain and another known HLC
      author, whose removal limit is met if removed. Test that a removed local device, missing, malformed,
      unknown-signer, cryptographically invalid, other-device, and removed-author-after-limit values are left alone;
      eligible values are signed again under the same HLC and queued; cover a second call and another key, an
      interrupted pass, a bad key; release a tag
- [ ] T056 [US4] Bump the tag in `src-tauri/Cargo.toml`; call `resign_rejected_once("attested-columns-1")` after the
      open (`src-tauri/src/instances/open.rs`), once the signers are loaded; test: eligible old local `0x01`
      foreign-author signatures become `0x02`, other columns are unchanged, a second open changes nothing, and a
      removed author's value after its limit stays invalid; a removed local signer is not used to vouch for anything
      (FR-022, SC-007)
- [ ] T057 [US4] Manual check (quickstart M6), after T056: link a new device to the operator's vault and compare the
      row counts of the 13 tables of research R12 with the host
- [ ] T058 [US4] `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test` for `sync::` and `identity::`; file
      size and inline-test checks

---

## Dependencies & Execution Order

- **Setup (T001–T004)** → **Foundational (T005–T018)** → US1 → US2 → US3 → Polish → US4 (after the merge of the
  first PR; T051 to T054 are one PR, T055 to T056 the second after the crate release).
- Within Foundational: T010 → T011 → T012; T013 → T014 → T015 → T016; T017 independent of the key work; T018 last.
- US1, US2 and US3 each depend only on the Foundation. They are done in the operator's order, one commit each, because
  US2 and US3 both touch `sync/inbound.rs` and `sync/session.rs`.
- Every "Extended" item of plan.md is changed together with its callers inside the task that names it.

## Parallel Opportunities

- T005–T009 (tests in separate files).
- T010 and T013 (separate modules).
- In US1: T019 with T020. In US2: T024 with T025. In US3: T034 with T035.

## Implementation Strategy

The Foundation is the MVP: it alone makes a vault open and sync under 0.6.1. Each story phase then lands as one commit
on the same branch, and the branch merges as one PR with a merge commit.
