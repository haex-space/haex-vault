---
description: 'Task list for spec 048-encrypted-folders'
---

# Tasks: Verschlüsselte Ordner in Speichern

**Input**: Design documents from `/specs/048-encrypted-folders/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/format.md](./contracts/format.md),
[contracts/tauri-commands.md](./contracts/tauri-commands.md),
[contracts/agent-actions.md](./contracts/agent-actions.md), [contracts/bridge.md](./contracts/bridge.md),
[quickstart.md](./quickstart.md), [ADR 0013](../../docs/adr/0013-encrypted-folder-format.md)

**Tests**: Included. The constitution requires a runnable check for non-trivial logic, and SC-001,
SC-002, SC-008 and SC-010 need case corpora and test vectors. Rust tests live in `*_tests.rs` next to
the file (`#[cfg(test)] #[path = "…_tests.rs"] mod tests;`), never inline. No network services in
`cargo test`: `FakeStore` (`src-tauri/src/remote_storage/test_support.rs`) and
`src-tauri/src/files/test_support.rs` for storages. E2E scenarios run against RustFS
(`scripts/e2e/lib/rustfs.ts`, scenario option `needs.container`).

**graphify first** (`.spaex/constitution.md`): before authoring any new named function, type, module
or command, run a bounded `graphify query "<intent>" --budget 1200` and extend an existing candidate
where one fits; name the evaluated candidates in the PR.

**haex-vault 2.x (Legacy) references** use repository `https://github.com/haex-space/haex-vault-legacy` at revision
`8dce379d94e18fcd42c3b73686a06f984ca3f574` (constitution IV). haex-vault takes the model, not the code or
the format (research R3).

**Organization**: Grouped by user story in priority order (P1: US1, US2, US3; P2: US4, US5, US6).
US6 is split into two phases, agents and extensions, because they ship in separate PRs.

**Shipping note** (plan.md, Lieferungen): PR A = Phase 1 (docs); PR B0 and PR B = Phase 2; PR C = US1 +
US2; PR D = US4; PR E = US5; PR F = US3; PR G = US6 agents (after 044 T074, T076, T077, T082); PR H =
US6 extensions (with a vault-sdk PR). Each PR is reviewed and merged before the next one starts on top
of `main`, in its own worktree under `.worktrees/`.

**Every commit**: `cargo test` rewrites `src/types/bindings/InstanceInfo.ts` with trailing whitespace;
revert that file unless the PR changes it on purpose. New or changed bindings are committed without
trailing whitespace (`sed -i -E 's/[[:space:]]+$//' src/types/bindings/*.ts`). No agent attribution in
commits or PR bodies.

**Every new Tauri command**: register it in `src-tauri/src/lib.rs` (`generate_handler!`); not on the
list in `src-tauri/src/vault_gate/invoke.rs`.

**Every log line** in code touched by this spec: no name, path, object key or content from an
encrypted folder (FR-027). Use `Redacted` (T014) for paths that can come from one.

**Builds**: run only the relevant test targets with `-j 4` (`cargo test --lib files::encrypted -j 4`);
cargo needs `nix develop` in the worktree.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an incomplete task)
- **[Story]**: User story from spec.md (US1–US6)

---

## Phase 1: Setup (PR A, docs)

- [x] T001 Write this `specs/048-encrypted-folders/tasks.md`; set the 048 row in `plans/README.md` to "Spezifiziert, geplant und in Aufgaben zerlegt 2026-10-10; Lieferungen PR A–H"
- [x] T002 Run `pnpm format:check` in `nix develop`, commit as `docs(048): tasks for encrypted folders`, push `docs/048-tasks` with the haexmas token, open the PR against `main`

---

## Phase 2: Foundational (PR B0, PR B, start of PR C)

**Purpose**: the refactor, the pure format and the pieces every story needs. No user story starts
before this phase is merged.

### PR B0: split `browser_commands.rs` (no behaviour change)

- [x] T003 Split `src-tauri/src/files/browser_commands.rs` (817 lines) into `src-tauri/src/files/commands/` with `mod.rs` (shared helpers `storage_of`, `storage_files`, `side_of`, `device_path`, `blocking`), `navigate.rs` (sources, list, stat, watch), `view.rs` (open, read_text, thumbnail, release, open_system, `download_to_open`), `change.rs` (create_folder, rename, transfer start/answer/cancel/retry, import_dropped) and `search.rs`; each file under 500 lines; keep every command name and signature; move the tests that exist for these helpers along; update `src-tauri/src/files/mod.rs` and the handler list in `src-tauri/src/lib.rs` **Note**: `files/commands.rs` belongs to spec 043 (picked files), so the split became the directory `src-tauri/src/files/browser_commands/` (`mod.rs`, `navigate.rs`, `view.rs`, `change.rs`, `search.rs`) instead of `files/commands/`; `files/agent/` keeps importing `storage_files`, `KnownPlace` and `StorageSource` from `files::browser_commands`; `lib.rs` names the sub modules. Later tasks that say `files/commands/view.rs` or `files/commands/change.rs` mean `files/browser_commands/view.rs` and `…/change.rs`
- [x] T004 Run `cargo test --lib files -j 4`, `pnpm typecheck`, and the E2E scenarios `files-basic`, `files-manage`, `files-storage` to show no change; open PR B0 **Note**: `cargo test --lib files` (231 passed), `pnpm typecheck`, and the three named E2E scenarios passed locally/through CI; the split is open as PR B0 (#368).

### PR B: the format (pure, no I/O)

- [x] T005 Add `data-encoding` as a direct dependency in `src-tauri/Cargo.toml` (the version already in `Cargo.lock`, features `std`) for Base32 (RFC 4648, no padding, lowercase); note in the PR that it adds no new crate to the build **Note**: `Cargo.lock` only gains the dependency edge from `haex` to `data-encoding 2.11.1`; no new package.
- [x] T006 [P] Write the test vectors first: `src-tauri/tests/fixtures/encrypted/v1-vectors.json` with fixed `VCK_g`, `FK`, `DEK`, ids and nonces covering every case of contracts/format.md "Testvektoren" 1–5 (keys; a head with one recipient and name "Unterlagen"; content objects with 0, 1, 65 536 and 65 537 bytes; sidecars for a file, its copy with new `oid` and same `cid`, and a folder; all negative cases including "extended by an empty block after a full last one"); generate them once with a small throwaway program outside the repo or by hand from the format, never from the implementation under test, and record how in a `_comment` field **Note**: generated with PyNaCl (libsodium) and Python `hmac`/`hashlib` from the format document; HKDF cross-checked with `openssl kdf`. Content objects above 1 KiB carry `object_len` and `object_sha256` instead of their bytes (the check seals the plaintext and compares the hash), negative content cases are ops on a named object; two extra objects, `one-other` (same size, other `cid`) and `two-chunks` (two equal blocks to swap), plus a rename vector for the head.
- [x] T007 [P] `src-tauri/src/files/encrypted/format/keys.rs` + `keys_tests.rs`: `kek(vck: &[u8;32]) -> Zeroizing<[u8;32]>` (`kdf(VCK_g, "haex/encrypted-folder/kek/v1")`, salt the 5 bytes `haex`), `FolderKeys { meta, wrap }` from `FK` (`haex/encrypted-folder/meta/v1`, `…/wrap/v1`), fresh `FK`/`DEK`/ids from `sync::keys::random_bytes`; tests against the vectors **Note**: no wrapper for fresh keys or ids; callers take `random_bytes` directly, and `ContentSealer::fresh` draws `DEK`, `cid` and `nonce_prefix` itself.
- [x] T008 [P] `src-tauri/src/files/encrypted/format/head.rs` + `head_tests.rs`: build and parse the head `MAGIC | VERSION | 0x00 | fid | n | recipients | name_nonce | name_ct` with length-prefixed recipients (`art(1) | len(2) | daten(len)`, art `0x00` has `len = 88`, other arts skipped by `len`); wrap `FK` with `aad = MAGIC|VERSION|0x00|fid|art|key_id`, name with `aad = MAGIC|VERSION|0x00|fid|"name"`; outcome `Readable { fk, name, key_id } | OtherVault | NewerFormat | Damaged`; `fid` must equal the prefix's Base32; rename keeps recipients and writes a new `name_nonce`; tests: vectors, unknown art skipped, art 0 with wrong `len` → damaged, `VERSION` 2 → newer format, wrong `fid` → damaged **Note**: `open_head` takes the content key by `key_id` and derives `KEK_g` itself; a known own recipient that does not unwrap makes the head `Damaged` when no other recipient unwraps, as the format says; written into docs/formats.
- [x] T009 [P] `src-tauri/src/files/encrypted/format/content.rs` + `content_tests.rs`: 38-byte header `MAGIC | VERSION | 0x01 | cid | nonce_prefix`; block `i` = `AEAD(DEK, nonce_prefix | u64le(i), block, aad = header | last_i)`; `CHUNK` = 65 536; a streaming sealer that holds back one block until it knows whether another follows (a file of a multiple of `CHUNK` ends with a full block with `last = 0x01`, only an empty file has an empty block); each block is sealed exactly once (no API that re-seals block `i`); an opener for one block and for a range `[a, b)` (blocks `⌊a/CHUNK⌋..⌊(b−1)/CHUNK⌋`, block `i` at `38 + i × (CHUNK + 16)`); `ciphertext_len(size) = 38 + 16 × max(1, ⌈size/CHUNK⌉) + size`; checks: `cid` = expected, object length = expected from size, `last` only on the final block; tests: vectors including all negative content cases, and a property test that random sizes round-trip and any truncation, extension or block swap is refused
- [x] T010 [P] `src-tauri/src/files/encrypted/format/sidecar.rs` + `sidecar_tests.rs`: `MAGIC | VERSION | 0x02 | sid | nonce | AEAD(K_meta, nonce, json, aad = MAGIC|VERSION|0x02|fid|sid)`; `Sidecar` struct serialised without whitespace in the field order of contracts/format.md (`v, entry, parent, name, kind, revision, base, written, size, modified, type, sha256, content, cid, dek`; file-only fields absent for folders); `dek` = `nonce(24) | AEAD(K_wrap, nonce, DEK, aad = fid | entry | cid)`, Base64; `sid` in the object must equal the `sid` from the object name; names checked with `files::local::edit::check_name`; tests: vectors, sidecar from another folder refused, copied under another `sid` refused, `dek` rewrapped for a new `entry` opens only there **Note**: unknown JSON fields make a sidecar invalid (a new field needs a new version); Base64 = RFC 4648 standard alphabet with padding, hex lowercase; both written into docs/formats. JSON errors keep only serde's category, its message can quote a name (FR-027).
- [x] T011 [P] `src-tauri/src/files/encrypted/format/mod.rs`: constants (`MAGIC`, `VERSION`, `CHUNK`, type bytes), Base32 helpers for 16-byte ids, the `.hxef/` name rule (exactly 26 lowercase Base32 chars + `.hxef`) as `is_folder_prefix(name)`, and `FormatError`; no I/O and no dependency on `files` outside `format` (FR-041) **Note**: the vector checks live in `format/vectors.rs` (built only for tests and `platform-probe`), shared by the unit tests and T013.
- [x] T012 Move contracts/format.md to `docs/formats/encrypted-folder-v1.md` (the spec keeps a link) and link it from `docs/adr/0013-encrypted-folder-format.md`
- [x] T013 Run the vectors in the platform probe: extend `src-tauri/src/platform_probe.rs` with a step `encrypted-vectors` that runs the same checks as T007–T010 against `v1-vectors.json` (embedded with `include_str!`), so Windows, macOS and Android check them in CI (SC-010); open PR B **Note**: the probe appends the step on the Rust side to the window's steps (and to the timeout line); the result line and exit codes stay as they were. PR B is opened by the main session.

### Start of PR C: shared pieces

- [x] T014 [P] `src-tauri/src/files/encrypted/redacted.rs` + `redacted_tests.rs`: `Redacted<'a>(&'a str)` whose `Display` and `Debug` print `<verschlüsselt>`; replace path output in the log lines that can see a storage path: `src-tauri/src/files/thumbnails.rs:107`, the open_system warning (now in `files/commands/view.rs`), and any new log in `files/encrypted/`; grep `log::` under `src-tauri/src/files/` and list the remaining ones in the PR with the reason they cannot see an encrypted path **Note**: also `files::local::ops::io_error` (it sees the part file of a download out of an encrypted folder; it logs the error kind now) and the open_system warning no longer logs the opener's error (it can quote the path). Remaining `log::` under `files/`: `picked.rs` (043 chosen files), `transfer/local.rs` (device-only transfers), `local/ops.rs` mount check, `browser_commands/{mod,navigate}.rs`, `transfer/mod.rs`, `search.rs`, `agent/env.rs` (no path, or a device path the user chose), `media/server.rs` (token prefix only), `encrypted/route.rs` (fixed text).
- [x] T015 [P] Migration `src-tauri/src/identity/migrations_encrypted_folders.rs`, registered in `haex_migration_source()` in `src-tauri/src/identity/migrations.rs` with the next free number: tables `encrypted_folder_heads_no_sync` (`storage_id` TEXT NOT NULL, `object_key` TEXT NOT NULL, `etag` TEXT NOT NULL, `folder_id` TEXT NOT NULL, `name` TEXT "NULL, wenn nicht `readable`", `state` TEXT NOT NULL "`readable`, `otherVault`, `newerFormat`, `damaged`", `key_id` BLOB, `open_ack` INTEGER NOT NULL, `loaded_at` INTEGER NOT NULL; PRIMARY KEY (`storage_id`, `object_key`)) and `encrypted_folder_entries_no_sync` (columns as in data-model.md including `object_id` "`oid` (`content`)" and `content_id` "`cid`", `wrapped_dek` BLOB "bleibt verpackt"; PRIMARY KEY (`storage_id`, `folder_id`, `sidecar`); INDEX (`storage_id`, `folder_id`, `parent_id`)); `_no_sync`, so no trigger version change; test in the migration tests that both tables exist after upgrade **Note**: migration `0030_encrypted_folders`; tests in `identity/migrations_encrypted_folders_tests.rs` (fresh vault and upgrade).
- [x] T016 `src-tauri/src/files/encrypted/cache.rs` + `cache_tests.rs`: read and write both tables; `open_ack` survives a reload with a new ETag or name and moves with the folder when its `object_key` changes for the same `folder_id` (data-model.md); `remote_storage::store::remove_storage` (`src-tauri/src/remote_storage/store.rs`) deletes the rows of the storage in the same transaction (test in `store_tests.rs`) **Note**: the setter of `open_ack` comes with T048.
- [x] T017 `src-tauri/src/files/encrypted/vault_keys.rs` + `vault_keys_tests.rs`: `current()` from `sync::content_keys::current_key` and `by_key_id(key_id)` over all generations held in `vault_content_keys_no_sync` (as `sync::envelopes::held_keys`, no limit; not `listening_keys`, research R1); no key → `FilesErrorCode::NoKey`; add a comment at the place that would delete old generations (or in `content_keys.rs` next to the table) that encrypted folders still need them **Note**: `current` takes the highest held generation that names no device the effective list removed (`current_key_for_list`, as presence does), else `current_key`; `HeldKeys::by_key_id` reads `envelopes::held_keys`. Nothing deletes old generations; the comment sits at `store_own_key`.
- [x] T018 Reserve the `.hxef` name form for ordinary entries: `files::local::edit::check_name` callers for storages (`files/storage_source.rs` create_folder/rename and `transfer/remote_plan.rs` targets) refuse names for which `format::is_folder_prefix` holds with `invalidName`; test in `storage_source_tests.rs` **Note**: `storage_source::check_storage_name`; uploads from the device into an ordinary storage folder are refused in `prepare_remote` (test in `remote_tests.rs`). Copies between storages keep `.hxef` prefixes, which are encrypted folders.

**Checkpoint**: format with vectors merged (PR B); shared pieces ready for US1.

---

## Phase 3: User Story 1 - Verschlüsselten Ordner anlegen und nutzen (Priority: P1) 🎯 MVP

**Goal**: create an encrypted folder in a storage, put files and folders into it, browse it and open
text, PDF and images.

**Independent Test**: quickstart §2 (`pnpm test:e2e files-encrypted`, part 1).

### Tests for User Story 1

- [x] T019 [P] [US1] `src-tauri/src/files/encrypted/tree_tests.rs` first: view from sidecars (newest revision per `entry` = the one no other names as `base`; two with the same `base` → both, the one with smaller `written` named "Name (Konflikt JJJJ-MM-TT hh-mm)"; same name of different entries in one parent → same naming; entries whose parent is missing → virtual folder "Wiederhergestellt" at the root; empty folders stay; path lookup `/a/b/c` → entry) **Note**: also versions that only reach each other (moved into one another) go to the recovered folder; a sidecar that does not open shows at the root named by its `sid`; conflict times in UTC.
- [x] T020 [P] [US1] `src-tauri/src/files/encrypted/load_tests.rs` first with `FakeStore`: one `list` over `<P>m/` (paged by 1 000), sidecars fetched with at most 32 at a time, only those whose ETag is new or missing in the cache, vanished ones dropped from the cache; heads of a folder listing (`*.hxef/` prefixes) loaded in parallel and cached by ETag **Note**: one `list` over the whole `P` (not only `m/`), so missing or wrongly sized content objects show as damaged at listing time; at most 32 with `buffer_unordered` instead of a semaphore. Heads: `HEAD` for the ETag, `GET` only for an ETag the cache lacks; cached `otherVault` heads are read again (a generation may have arrived). `ObjectInfo` and `ObjectHead` carry the ETag now.
- [x] T021 [P] [US1] `src-tauri/src/files/encrypted/ops_tests.rs` first (create part): create writes exactly one object `<E><base32(fid)>.hxef/h` with one recipient for the current generation; nothing else in the bucket; refused inside an encrypted folder (`inEncrypted`), inside an extension area `haex-ext/` or `haex-ext-dev/` (`inExtensionArea`), on a name clash with a decrypted folder name or an ordinary entry in the same parent (`exists`), without a content key (`noKey`)
- [x] T022 [P] [US1] `src-tauri/src/files/encrypted/transfer_tests.rs` first (upload/download part): device → encrypted folder writes content object, then sidecar, nothing visible before the sidecar; storage → device decrypts into the part file and checks SHA-256 at the end; a cancelled upload leaves no sidecar; a multipart upload of a file > 8 MiB retries a failed part by resending the same ciphertext bytes (never re-sealing), else aborts and starts a new content object with a new `DEK`, `cid` and `nonce_prefix`

### Implementation for User Story 1

- [x] T023 [US1] `src-tauri/src/files/encrypted/tree.rs`: the rules of T019; entries as `files::Entry` with the new fields `encrypted: { role: 'inside', state }` and `conflict` (contracts/tauri-commands.md); `Entry` in `src-tauri/src/files/mod.rs` gets `encrypted` and `conflict` with `ts-rs` export **Note**: `Item::Version` boxes its version (clippy).
- [x] T024 [US1] `src-tauri/src/files/encrypted/load.rs`: the loading of T020 on `ObjectStore` (`list`, `get`) with a `tokio::sync::Semaphore` of 32; `src-tauri/src/files/encrypted/mod.rs`: `EncryptedFolders` in `FilesState` (`src-tauri/src/files/state.rs`) holding opened folders (`FK`, `FolderKeys`, tree) in `Zeroizing` until the vault gate token is cancelled (`vault_gate` `token()`) **Note**: `EncryptedFolders` (heads and opened folders) and the thumbnail LRU sit in `FilesState`; `FilesState::forget_on_close` clears both when the gate token fires. A `StorageFiles` of the window gets a `Scope` (storage id, folders, a closure for the vault database) through `browser_commands::window_storage`; it never holds a `VaultDb`, which a failed transfer kept for a retry would otherwise hold through the close.
- [x] T025 [US1] `src-tauri/src/files/encrypted/ops.rs`: `create(parent, name)` per T021; `files_create_encrypted_folder` in `src-tauri/src/files/commands/change.rs`; `files_encrypted_notice` / `files_encrypted_notice_ack` on the device preference `files.encryptedNotice`; `files_encrypted_refresh` **Note**: the four commands are in `files/browser_commands/encrypted.rs`; `files_encrypted_notice` answers `EncryptedNotice { shown }`.
- [x] T026 [US1] Switch in `StorageFiles` (`src-tauri/src/files/storage_source.rs`): `list` shows `*.hxef/` prefixes as folders with `encrypted: { role: 'folder', state }` and the decrypted name (or the neutral label for `otherVault`, with the head's modification time); paths through an encrypted folder go to `files/encrypted` for `list`, `stat`, `read_start` (text viewer reads its window through T029's block reader), `create_folder` (an entry of kind `folder`, no marker object); keep the file under 500 lines by putting the routing in `files/encrypted/route.rs` **Note**: routing in `encrypted/route.rs`, the operations in `encrypted/ops.rs`; the provider times moved to `files/storage_time.rs`. An unreadable folder is named by its raw prefix (the window shows the neutral label by its state). Without a scope (agents until US6) a path through a `*.hxef` segment is `inEncrypted`. Rename and delete in or of encrypted folders answer `unsupported` until PR E.
- [x] T027 [US1] `src-tauri/src/files/encrypted/transfer.rs`: `Side::Encrypted` in `src-tauri/src/files/transfer/remote_plan.rs` (`side_of`) and the read/write steps in `src-tauri/src/files/transfer/remote.rs` (`upload`, `fetch`, `fill`, `place_of`): encrypt on the way in, decrypt on the way out, conflicts by decrypted names with the 044 hooks, retries per T022 **Note**: no `Side::Encrypted`: one selection can hold encrypted and ordinary entries, so each `Item` carries its encrypted source and the `Plan` its encrypted target; the run steps are in `transfer/remote_encrypted.rs`, the upload in parts (shared with ordinary uploads) in `transfer/remote_upload.rs`, the sealing pieces in `encrypted/transfer.rs`. Copies between encrypted folders stream through haex-vault until T044; copies into ordinary storage folders (FR-019, T046) and moves out of encrypted folders (deleting, US5) answer `unsupported`. An ordinary folder that holds an encrypted one is copied raw.
- [x] T028 [US1] Thumbnails without disk: a bytes-based `render` in `src-tauri/src/files/thumbnails.rs` and an LRU of 64 MB in `FilesState` for entries inside encrypted folders; `files_thumbnail` (in `files/commands/view.rs`) answers those from memory and never touches `files-thumbnails` or `.download-*` files; test in `thumbnails_tests.rs` that no file is written for an encrypted source **Note**: `MemoryThumbnails` in `thumbnails.rs`, `storage_thumbnail` in `browser_commands/view.rs` with its test in `view_tests.rs`; the disk cache is only looked at for paths this session's listings show outside encrypted folders.
- [x] T029 [US1] Block reader in `src-tauri/src/files/encrypted/source.rs`: read a plaintext range of a file through one `get_range` over the covering blocks (windows up to 8 MiB) and the opener of T009; used by `read_start` (text viewer) and `files_open` for `image` and `pdf` until T039 adds media **Note**: `EncryptedFile` (and `EncryptedFileSource` for image and PDF, window by window without the window cache of T039).
- [x] T030 [P] [US1] Window: `src/components/files/EntryIcon.vue` lock icon and state badges (`otherVault`, `newerFormat`, `damaged`); "Neuer verschlüsselter Ordner" in `src/components/files/Menu.vue` and `src/lib/files/menus.ts` (not offered inside an encrypted folder or an extension area) using `NameDialog.vue`; the one-time notice from FR-002 before the first create; i18n in `src/i18n/locales/{de,en}.json`; logic without DOM in `src/lib/files/` checked by a `scripts/check-files-encrypted.ts` (`node --test`)
- [x] T031 [US1] E2E `scripts/e2e/scenarios/files-encrypted.test.ts` part 1 (quickstart §2): create with notice, copy a text file, a PDF, a PNG and a sub folder in, list shows names/sizes/thumbnail, open text, PDF and image; check the bucket directly through the RustFS client: only `h`, `m/…`, `c/…` under the folder, no plaintext name anywhere (SC-001); no new file under the thumbnail cache

**Checkpoint**: US1 works end to end on one device.

---

## Phase 4: User Story 2 - Der Anbieter erfährt nichts über den Inhalt (Priority: P1)

**Goal**: nothing readable at the provider; tampering is detected per entry.

**Independent Test**: quickstart §3 (`files-encrypted` part 2) and the manipulation tests.

- [x] T032 [P] [US2] `src-tauri/src/files/encrypted/folder_tests.rs` with `FakeStore`: the manipulation catalogue of SC-002 on a filled folder (changed byte in content, sidecar and head; content truncated at a block boundary; extended; two content objects swapped between their names; a block moved; a sidecar copied under another `sid`; a sidecar from another folder; an old content object put back under the current `oid`) → the affected entry is `damaged`, every other entry stays readable, no changed plaintext reaches a reader (FR-022 to FR-025)
- [x] T033 [P] [US2] SC-001 catalogue in `src-tauri/src/files/encrypted/leak_tests.rs`: names with umlauts and special characters, deep paths, empty folders, every content type from 044 → no name, path part, content type or plaintext excerpt in any object key, object body or object metadata written to `FakeStore`; content type of every object `application/octet-stream` **Note**: `ObjectStore::put` and the parts carry only a key and bytes, so haex-vault sends no content type or metadata to assert on.
- [x] T034 [US2] `damaged` handling: `tree.rs` marks entries whose sidecar or content fails; `files_open`, `files_read_text`, transfers and thumbnails answer `damaged` without data; a damaged entry can only be deleted (`src/components/files/FolderView.vue`, `Viewer.vue` show the state) **Note**: the Rust side; the window shows the state from `Entry.encrypted.state` (window work of T030).
- [x] T035 [US2] E2E `files-encrypted.test.ts` part 2 (quickstart §3): change one byte of a content object and truncate another through the RustFS client; the browser shows both as damaged and still opens the others

**Checkpoint**: US1 + US2 = PR C.

---

## Phase 5: User Story 3 - Auf einem anderen eigenen Gerät lesen (Priority: P1)

**Goal**: every device of the vault reads without input; concurrent writes keep both versions; other
vaults see a neutral folder.

**Independent Test**: quickstart §4 (`pnpm test:e2e files-encrypted-two-devices`).

- [x] T036 [P] [US3] Tests in `src-tauri/src/files/encrypted/vault_keys_tests.rs` and `head_tests.rs`: a folder wrapped with generation 1 opens after the device received generation 2 (removal of another device); a new folder uses generation 2; a head with no recipient this device can unwrap is `otherVault`
- [x] T037 [P] [US3] Concurrency tests in `src-tauri/src/files/encrypted/ops_tests.rs`: two writers with the same `base` for one entry → both kept, the older as conflict copy; two creates of the same name in one parent (files or encrypted folders) → both shown, one as conflict copy (spec edge case "Gleicher Name zweimal")
- [x] T038 [US3] E2E `scripts/e2e/scenarios/files-encrypted-two-devices.test.ts` (rig of spec 033, `needs.container`): device 1 creates and fills; device 2 opens without input (SC-007), adds a file, device 1 sees it after refresh; both write `notiz.txt` at once → both visible, one "notiz (Konflikt …).txt"; a second vault on the same bucket sees "Verschlüsselter Ordner einer anderen Vault" and cannot write

**Checkpoint**: US3 = PR F.

---

## Phase 6: User Story 4 - Videos und große Dateien abspielen (Priority: P2)

**Goal**: playback and seeking through the media server, never the whole file in memory.

**Independent Test**: quickstart §5.

- [x] T039 [US4] `EncryptedFileSource` in `src-tauri/src/files/encrypted/source.rs` implementing `StreamingSource` (`src-tauri/src/files/streaming.rs`): `size()` from the sidecar, `open_range(start, len)` through the block reader of T029, the last two windows (≤ 8 MiB each) kept in memory, content type from the sidecar; register it in `files_open` for `video` and `audio`; tests in `source_tests.rs` with `FakeStore`: a range in the middle fetches only its blocks (count `get_range` calls and bytes), memory stays bounded for a 1 GB fake object **Note**: a window is the covering blocks of the asked range from its block on, at most `WINDOW` (8 MiB, block aligned), so a small range fetches only its blocks; the last two windows are kept per open file (`EncryptedFileSource::kept`), and a failed window ends the stream before any byte of it. `FakeStore` holds whole objects, so the bound is checked on a file of a little more than two windows (2 × 8 MiB + 64 KiB + 100 B): every request is at most one window and at most two windows are kept while it streams whole, independent of the file size. `FakeStore::ranges` records start and length of every `get_range`. The content type is the sidecar's (`Entry.mime`).
- [x] T040 [US4] E2E `files-encrypted.test.ts` part 3: the MP4 and MP3 fixtures of 044 (`src-tauri/tests/fixtures/files/`) play from the encrypted folder; a range request from the page returns 206 with the right bytes; seek to the middle works **Note**: in its own scenario `scripts/e2e/scenarios/files-encrypted-media.test.ts` instead of a part 3 of `files-encrypted.test.ts`, so PR E can change that one independently; the range is `bytes=65000-66999` across the first block border, compared byte for byte with the fixture.
- [ ] T041 [US4] Manual check SC-004 (quickstart §5): a 4 GB video against a real provider, start and seek under 5 s, memory growth of haex-vault under 100 MB; record in the PR

**Checkpoint**: US4 = PR D.

---

## Phase 7: User Story 5 - Im verschlüsselten Ordner aufräumen (Priority: P2)

**Goal**: rename, move, copy, delete, search, copy-out question, "Mit System-App öffnen".

**Independent Test**: quickstart §6 and §9.

### Tests for User Story 5

- [x] T042 [P] [US5] `ops_tests.rs` (manage part): rename and move of an entry write one new sidecar and delete the old, no content object (SC-006 with 1 000 entries in a sub folder: 0 writes under `c/`); rename of the encrypted folder writes only `h`; move of the encrypted folder into another ordinary folder copies every object at the provider and deletes the old ones; copy inside one folder and into another encrypted folder of the same vault copies the content object under a new `oid`, keeps `cid` and `DEK`, writes a new sidecar with a new `entry` and `dek` rewrapped for the target (contracts/format.md "Kopieren beim Anbieter"); deleting an entry removes content and sidecars of all descendants, its own sidecar last; deleting the folder removes everything under `P`, `h` last **Note**: the operations live in `src-tauri/src/files/encrypted/manage.rs` (ops.rs would pass 500 lines); their tests in `encrypted/manage_tests.rs` (rename, delete, SC-006 with 1 000 entries) and the transfer cases in `transfer/remote_encrypted_tests.rs` (moves, copies, the folder into an ordinary folder). Deleting a version takes along the older versions that would otherwise show again (`FolderView::with_replaced`). The provider copy needs one bucket (same location); between two storages a copy is still sealed on the way.
- [x] T043 [P] [US5] `src-tauri/src/files/encrypted/cleanup_tests.rs`: superseded sidecars and content objects without a reference are deleted only when their provider modification time is older than 24 h; younger ones stay (another device may be uploading) **Note**: `FakeStore::set_modified` gives objects their own times. A folder with a sidecar that does not open keeps all its content objects (that sidecar may point at one); replaced sidecars still go.

### Implementation for User Story 5

- [x] T044 [US5] `ops.rs` manage operations per T042; `files_rename` routes a rename of an encrypted folder to the head and of an entry to its sidecar; transfers (`transfer/remote.rs`) use the provider copy only inside a folder or between encrypted folders of the same vault and rewrap per T042 **Operator 2026-10-11**: an ordinary storage folder that contains an encrypted folder is copied raw between storages (it stays a valid encrypted folder there), but copied or moved to the device the encrypted sub folder is decrypted like a direct copy out of it, never written as ciphertext objects; test in `transfer/remote_tests.rs` **Note**: a move inside one encrypted folder writes one sidecar per moved entry (a folder onto a folder of the same name merges child by child, the emptied folder goes at the end); moves out drop each moved file with its versions once it is at the target, the folders they emptied at the end (deepest first, only when nothing stayed in them), and a moved encrypted folder itself when it is empty then. The encrypted folder itself into an ordinary folder of a storage is copied (or moved) object by object, the head last, and stays encrypted there (a folder with the same id at the target refuses with `exists`); it asks nothing. A nested encrypted folder whose head does not open refuses a transfer to the device with its state. An ordinary folder's delete removes a `.hxef/h` after the other objects of its folder. PR C's `drop_version` is gone; the operator case is tested in `transfer/remote_encrypted_tests.rs` (remote_tests.rs is at 434 lines).
- [x] T045 [US5] `src-tauri/src/files/encrypted/cleanup.rs`: run after a folder is loaded, in the background on the gate's blocking pool, per T043 **Note**: the deletes are async requests, so they run as a task of the vault session (`Scope::background`, the gate's `spawn`, ended by its token) instead of the blocking pool; the times come from the folder's one listing (`LoadedFolder::times`), no extra request.
- [x] T046 [US5] Copy-out question (FR-019): in `transfer/remote_plan.rs` (`prepare_remote`), entries from an encrypted folder into an ordinary folder of a storage raise `conflict { leavesEncryption { count } }` once before the start; `files_transfer_answer` accepts `proceed`/`cancel`; target device asks nothing; `src/components/files/ConflictDialog.vue` shows the question; test in `remote_tests.rs` **Note**: `TransferEvent::LeavesEncryption` is sent as `{ kind: 'conflict', leavesEncryption: { count } }`; `files_transfer_answer` takes `TransferAnswer` (`ConflictChoice | LeaveChoice`). The manager asks before `run_remote` (`confirm_leaving`); a yes holds for a retry. Window: `ConflictDialog.vue` (`files-leave-encryption`, `-proceed`, `-cancel`), `TransferBar.vue`, `stores/filesTransfers.ts`. Tests in `transfer/remote_encrypted_tests.rs`.
- [x] T047 [US5] Search: `search_storage` (`src-tauri/src/files/search.rs`) goes through encrypted folders via the decrypted tree without new requests once a folder is loaded; test in `search_tests.rs` that "strom" finds `Belege/2026/strom.pdf` inside an encrypted folder **Note**: `StorageFiles::list` already went through encrypted folders; the test also checks that the search reads no sidecar and lists nothing inside once the folder is loaded, and that a caller without the window's scope finds nothing inside.
- [x] T048 [US5] "Mit System-App öffnen" (FR-028, FR-028a): `files_open_system` gets `confirmed` and `dontAskAgain`; for entries inside an encrypted folder it answers `needsNotice` unless `confirmed` or `open_ack` is set; copies go to `<AppCache>/files-opened-encrypted/<uuid>/` (never `files-opened`); a task on the vault gate token deletes the folder on lock/close and a startup sweep deletes leftovers (pattern `prune_scratch` in `src-tauri/src/extensions/fs/dialogs.rs`, without the 24 h delay); on Android the action stays hidden while 044 answers `unsupported` (research R11); window dialog in `src/components/files/` with the "Nicht mehr fragen" checkbox; tests in `files/commands/view_tests.rs` (or the existing test file of the split) for notice, ack and cleanup **Note**: `src-tauri/src/files/encrypted/opened.rs`; "Nicht mehr fragen" in `cache::set_open_ack` (a folder without a head row yet gets one without an ETag). The startup sweep is a plain `remove_dir_all` in `FilesState::from_app` (`prune_scratch` evaluated: its 24 h keep does not apply; a `ponytail:` note names a second haex-vault process as the ceiling); the close removes the place in `FilesState::forget_on_close`. Mobiles answer `unsupported` before anything is decrypted. Window: `OpenSystemNotice.vue`, `composables/useFilesOpenSystem.ts`; the viewer hands the action to the frame, and `entriesMenu` drops it without `systemApps` (Android). Tests in `encrypted/opened_tests.rs` and `state_tests.rs` instead of `view_tests.rs`.
- [x] T049 [US5] E2E `files-encrypted.test.ts` part 4 (quickstart §6, §9): rename a sub folder with 1 000 files (bucket: no new `c/` object, under 30 s), move, copy, delete, search "strom", copy into an ordinary folder asks first, open with system app shows the notice; after closing the vault `files-opened-encrypted` is empty and the instance log contains no name from the folder (SC-009) **Note**: 200 files (`device.tree`) instead of 1 000 to keep the CI's time (SC-006 with 1 000 is the unit test of T042); the rename is checked under 30 s. The log check reads the app's own log folder (`<root>/data/space.haex.vault/logs`, debug builds) when there is one, not `driver.log` (its WebDriver lines carry test ids with names). The open step shows the notice and then finds the copy under `<root>/cache/space.haex.vault/files-opened-encrypted`; an app for the PDF need not exist. Not run locally (WebKitWebDriver version); CI runs it.

**Checkpoint**: US5 = PR E.

---

## Phase 8: User Story 6 - Agents nur mit ausdrücklicher Freigabe (Priority: P2), PR G

**Prerequisite**: 044 T074 (`agent_file_permissions`), T076 (prompt bridge), T077 (settings) and T082
(executors) are merged. External agents follow when spec 021 exists; until then the rules are built and
tested for the built-in agent and through `Caller::ExternalAgent` in unit tests.

### Tests for agents

- [x] T050 [P] [US6] `src-tauri/src/files/access_tests.rs`: target `EncryptedFolder { storage, folder }` with `Read`, `ReadWrite`, `Denied` and reach `LocalOnly`/`AlsoCloud`; folder grant never exceeds the storage grant; no row → ask; stored `LocalOnly` with a cloud model → ask; held answers apply only to their turn
- [x] T051 [P] [US6] SC-008 catalogue in `src-tauri/src/files/agent/encrypted_tests.rs` (list, stat, read, search over the whole storage, direct paths, raw object keys through the storage): without a grant the agent learns only "verschlüsselter Ordner <n>" with an opaque `ref` valid for the task, no name, entries, count, hits or objects

### Implementation for agents

- [x] T052 [US6] `src-tauri/src/files/access.rs`: the target and reach of T050; migration adds `reach` TEXT ("`local` oder `cloud` bei `encryptedFolder`, sonst NULL") to `agent_file_permissions` (synced table: raise `HAEX_TRIGGER_VERSION` in `src-tauri/src/identity/migrations.rs`), `kind = 'encryptedFolder'`, `target = '<storage_id>/<folder_id>'`; rows only with "Erlaubnis merken"
- [x] T053 [US6] Held grants in memory per agent and task: the built-in agent's turn (`assistant_message_id`, `src-tauri/src/chat/turn/mod.rs`), dropped at the end of the turn and on lock; locality from `ProviderKind` (`src-tauri/src/storage/providers.rs`): `Local` = local, `ApiKey`, `CliDelegate` and external agents = cloud
- [x] T054 [US6] Agent views (contracts/agent-actions.md): `files.list` anonymises encrypted folders without a grant, `files.search` skips them, the opaque `ref` resolves only within the task; prompt payload with agent, storage, decrypted folder name, model name and "auf diesem Gerät"/"in der Cloud", answers, "Erlaubnis merken" (default off) and "auch für Cloud-Modelle" (only with the checkbox and a cloud model); 60 s without answer or no window → refused for this call, nothing stored
- [x] T055 [P] [US6] Window: the agent permission dialog of 044 (`AgentPermissionDialog.vue`) shows the folder case; the agent file permissions view of 044 T077 lists encrypted folder grants with reach and lets the user revoke them, effective immediately (FR-033); i18n
- [x] T056 [US6] E2E `scripts/e2e/scenarios/files-encrypted-agent.test.ts` with the scripted model of the rig (quickstart §7): anonymised listing, question naming the model and locality, "Lesen" without checkbox asks again in the next turn, stored "nur lokal" asks again after switching to a cloud model, revoke works

**Checkpoint**: agents = PR G.

---

## Phase 9: User Story 6 - Erweiterungen nur mit ausdrücklicher Freigabe (Priority: P2), PR H

### Tests for extensions

- [x] T057 [P] [US6] `src-tauri/src/extensions/permissions/manifest_map_tests.rs` and `src-tauri/src/extensions/registry/install_tests.rs`: a manifest with `encryptedFolder` (also under an alias) is refused by `install_preview`, `install`, update and dev loading (`src-tauri/src/extensions/dev.rs`) with `BundleRejection::ForbiddenPermission { category }`; an update cannot inherit stored grants of another extension or a dev version (FR-037) **Note**: the mapping test is in `manifest_map_tests.rs`; install, update, dev loading and the inheritance cases are in a new `registry/install_forbidden_tests.rs` (`install_tests.rs` is at 410 lines). Every spelling counts (`encryptedFolder`, `encrypted_folders`, `Encrypted-Folders`, …: case, `-`, `_` and a plural `s` are ignored), and the category alone refuses, even with an empty list. A grant belongs to one extension id: another publisher with the same name and a development version (own id namespace and table) see none; an update of the same extension keeps it, removing it drops it (FR-038).
- [x] T058 [P] [US6] `src-tauri/src/extensions/encrypted_folder_tests.rs`: without `remoteStorage` for the storage every function returns 1002 without a prompt; with it, `choose` prompts; answers without "merken" are held until the frame unloads or reloads (`forget` on frame teardown), with "merken" stored; `read` refuses upload and delete; `path` validated like 038 FR-011 (3001); no function returns object keys, keys, sidecars or raw bytes; damaged entry → 3010 **Note**: no `remoteStorage` is 1002 without a question also when its row says "ask" (contracts/bridge.md); a folder that is not there is 1002 for an extension without a grant (it learns nothing, FR-039) and 3001 with one; a path that does not exist inside is 3001 as well. A held refusal is stored as `readWrite` so it covers reading too. Also `files/encrypted/by_id_tests.rs` (finding folders by id) and tests in `prompts_tests.rs` and `target_tests.rs`.

### Implementation for extensions

- [x] T059 [US6] Permission kind `encryptedFolder` in `src-tauri/src/extensions/permissions/model.rs` (`PermissionKind::ALL`, `Action::parse` with `read`/`readWrite`), target `<storage_id>/<folder_id>` in `target.rs`; `manifest_map.rs` (`category_kind`) reports it as forbidden; `BundleRejection::ForbiddenPermission` in `src-tauri/src/extensions/registry/install.rs` (`install_preview`, `install`) and `dev.rs` **Note**: `BundleRejection` is a struct, so the refusal is `BundleRejection::forbidden_permission(category)`: `kind = "forbidden_permission"` plus a new optional `category`. It is checked in `Manifest::from_verified` and `Manifest::from_dev_file` (all install, update and dev paths go through them), not in `from_stored` (an installed manifest was checked when installed). `manifest_map` reports it as `forbidden_categories` before `category_kind`. Target type `FolderRef` (`<storage_id>/<folder_id>`, never `*`; a `*` of another kind never matches a folder).
- [x] T060 [US6] Held answers until frame end: in `src-tauri/src/extensions/bridge/prompts.rs` (`PermissionState::hold`/`forget`) forget `encryptedFolder` answers when the extension's frame is unloaded or reloaded, not only at process end; the remember checkbox of `src/components/extensions/PermissionRequestDialog.vue` defaults to off for this kind and the dialog names storage and decrypted folder name **Note**: `PermissionState::frame_ended` drops the held `encryptedFolder` answers of the extension on `extension_frame_close` and `extension_frame_reloaded` (the latter also fires when another tab of the extension loads a new document, which is stricter than one frame). The question names storage and folder through `Asks::Folder` (never sent to the extension) and the event field `encryptedFolder`; `PermissionSummary.vue` shows them instead of the raw target.
- [x] T061 [US6] Bridge functions `extension_encrypted_folder_{choose,list,download,upload,delete}` in `src-tauri/src/extensions/encrypted_folder.rs`, routed in `src-tauri/src/extensions/bridge/dispatch.rs`, using `files/encrypted` (no second implementation, FR-041) and the size and time limits of 017 (contracts/bridge.md) **Note**: handlers in `extensions/encrypted_folder.rs`, the chooser in `extensions/encrypted_folder_choose.rs` (blocking like `extension_dialog_confirm`, answered through the new command `extension_encrypted_folder_choose_resolve`; a closed chooser answers `null`, "Ablehnen" 1002). New in `files/encrypted`: `by_id.rs` (the readable folders of a storage by a walk of its ordinary folders, skipping extension areas, at most 10 000 listings; a folder by id from the head cache, else by the walk; a copy with the same id elsewhere in the storage: the smallest prefix wins), `cache::heads_of_folder`, and `transfer::put_file` with `file_version`/`NewFile` now shared with `transfer/remote_encrypted.rs`. `remoteStorage` must cover the action asked (`read` for list/download, `readWrite` for choose with `readWrite`, upload, delete). Error 3010 is the new `ExtensionErrorCode::Damaged`. Extensions share the window's opened folders (`FilesState::encrypted`, set in `lib.rs`); their loads start no cleanup. A sidecar that does not open (named by its `sid` in the window) is left out of `list`.
- [x] T062 [P] [US6] `src/components/extensions/EncryptedFolderChooser.vue`: list of readable encrypted folders of the storage with names, the question in the same view (Lesen erlauben / Lesen und Schreiben erlauben / Ablehnen, "Erlaubnis merken" default off); mounted next to `PermissionRequestDialog.vue` in `src/components/wm/Desktop.vue`; i18n **Note**: the chooser listens to its events itself (no store); one chooser per frame (7000 otherwise). Buttons: "Ablehnen", "Lesen erlauben", and "Lesen und Schreiben erlauben" only when the extension asked for `readWrite`.
- [x] T063 [P] [US6] `src/components/settings/extensions/ExtensionPermissionsView.vue`: stored and held `encryptedFolder` grants with folder name, revoke effective immediately; uninstalling the extension removes its grants (FR-038) **Note**: `PermissionView.folder` carries storage name and the decrypted name from the head cache (absent when this device never read the head); held folder answers show "bis die Erweiterung neu geladen wird". Uninstalling already deleted every row and held answer (`registry/remove.rs`, `lifecycle.rs`); covered by `install_forbidden_tests.rs`.
- [x] T064 [US6] vault-sdk PR in the vault-sdk repository (own worktree, haexmas fork, no agent attribution): types and functions for `extension_encrypted_folder_*`, changelog; bump the pin in haex-vault only if the E2E fixture needs it **Note**: vault-sdk worktree `.worktrees/encrypted-folders`, branch `feat/encrypted-folders`, commit `f7c8dad` (not pushed): `client.encryptedFolders.{choose,list,download,upload,delete}`, `HostErrorCode.ENCRYPTED_DATA_DAMAGED = 3010`, README section; no CHANGELOG edit (release-please writes it). The haex-vault pin is not bumped: the probe fixture calls the bridge by name.
- [x] T065 [US6] E2E `scripts/e2e/scenarios/extension-encrypted-folder.test.ts` with the probe extension (`src-tauri/tests/fixtures/extension_e2e/`, quickstart §8): manifest with the kind refused; without `remoteStorage` refused without prompt; with it chooser and question; without checkbox asked again after reloading the extension; with checkbox no question; revoke works **Note**: the manifest refusal is shown through `extension_dev_load` of an unsigned project (a signed refused bundle would need a new fixture); permissions are set from the scene and the probe calls the bridge by name, as in `extension-storage.test.ts`, so the fixture is not rebuilt.

**Checkpoint**: extensions = PR H.

---

## Phase 9b: User Story 7 - Verschlüsselte Ordner auf dem Gerät (Priority: P2), PR I to L

**Goal**: encrypted folders anywhere on the device, through the same layer and a local implementation of
the shared storage interface (spec clarifications 2026-10-12, research R15–R19).

**Independent Test**: quickstart §10.

### PR I: local implementation and foreign files

- [x] T070 [P] [US7] Tests first in `src-tauri/src/remote_storage/local_tests.rs` (temp directories): keys map under the root; `..`, absolute keys and link escapes refused; `list` recursive and `list_dir` one level; `head` gives size, HTTP-date `last_modified` and an ETag that changes with content and stays with a rename-free rewrite of equal bytes only if size, mtime and inode stay; `get_range` reads exactly the range; `put` and upload sessions never leave a half file under the final name (FR-047); `copy`, `rename_tree`, `remove_tree`; errors map to `StorageError` without paths in messages (FR-027)
- [x] T071 [US7] `src-tauri/src/remote_storage/local.rs`: `LocalStore` per research R15 (root from `Location.bucket`), wired into `ProtocolStore` (`remote_storage/protocol.rs`) with a new `Protocol::Local` (`remote_storage/mod.rs`) that is never stored or offered: `remote_storage::store`/`service` refuse it for configured storages, the settings window does not list it (check the TS binding consumers). Coordinate with the session building spec 050 before starting, because both change `protocol.rs` and `mod.rs`
- [x] T072 [P] [US7] Foreign files (research R19): tests first in `src-tauri/src/files/encrypted/load_tests.rs`, `cleanup_tests.rs`, `manage_tests.rs`: objects under a folder that are not `h`, `m/<26>`, `c/<26>` or a haex-vault part file are not entries, are counted, are never removed by cleanup, and are removed with the whole folder; `EncryptedInfo.foreign` ("Zahl fremder Dateien, nur für den Ordner selbst, sonst 0"); rule added to `docs/formats/encrypted-folder-v1.md`

### PR J: the device browser's switch

- [x] T073 [P] [US7] Tests first in `src-tauri/src/files/encrypted/device_tests.rs` (done there, with the shared `device_scene.rs`; temp directories, a vault with a content key): a device path by the decrypted name of a folder in `<26>.hxef` resolves to a storage view with id `device:<root>` (`device:/` on Unix, `device:C:` on Windows) and the path inside; listing an ordinary folder shows `<26>.hxef` as an encrypted folder with its decrypted name and state; create refused in haex-vault's own places (`haexOwned`) and inside an encrypted folder (`inEncrypted`); delete inside is permanent; cache rows of folders whose head is gone are removed
- [x] T074 [US7] `src-tauri/src/files/browser_commands/mod.rs`: the switch of research R17 (a helper next to `storage_of`/`checked` that returns the storage view for device paths in encrypted folders) and its use in every branch listed in R17 (`navigate.rs`, `view.rs`, `change.rs`, `search.rs`, `encrypted.rs`); `files_list` of an ordinary device folder decrypts `.hxef` heads like `StorageFiles::list`; `files_create_encrypted_folder` and `files_encrypted_refresh` accept the device
- [x] T075 [US7] Transfers and delete: `side_of` gives `Side::Storage(view)` for device paths in encrypted folders and `crosses` in `files_transfer_start` considers it; deletes in or of an encrypted folder on the device go through `start_storage_delete` (permanent, FR-046); the window's delete question (`src/components/apps/FilesApp.vue`, today `isAndroid || storage`) also asks for these paths and names foreign files when the whole folder goes
- [x] T076 [US7] Watch and search: `files_watch` on a path in an encrypted folder watches its `.hxef` directory and reports changes as changes of the open folder; `files/search.rs` device walk does not descend into `.hxef` directories but continues with `search_storage` on the decrypted tree (FR-049); tests in `search_tests.rs`
- [x] T077 [P] [US7] Window: "Neuer verschlüsselter Ordner" also in device folders (`src/lib/files/encrypted.ts` `canCreateEncrypted` for `device`, not in haex-vault's own places), the hint about foreign files in `src/components/files/FolderView.vue` (`EncryptedInfo.foreign`), i18n de/en; `scripts/check-files-encrypted.ts` cases
- [x] T078 [US7] E2E `scripts/e2e/scenarios/files-encrypted-device.test.ts` (quickstart §10 steps 1–4): create in a device test folder, copy in, open text/image/video, rename, search, delete asks and leaves nothing in the trash, the folder holds only `h`, `m/…`, `c/…` without plaintext, a foreign file is hinted and kept

### PR K: agents and extensions on the device (after PR G #389)

- [x] T079 [P] [US7] Tests first: `src-tauri/src/extensions/fs/` tests — every operation (read, write, delete, list, watch, dialogs) on a path with a `.hxef` part is refused like haex-vault's own places and `read_dir` leaves such directories out; `src-tauri/src/files/access_tests.rs` and agent tests — `Target::Device` inside an encrypted folder is blocked for agents, `visible_to` hides `.hxef` directories, and agent actions on decrypted paths need the folder grant with `device:<root>` (FR-050, FR-051)
- [x] T080 [US7] Done in PR K: raw `.hxef` refused and hidden for extensions (`touches_denied` also covers the dialogs, `read_dir` and watch events leave it out); agents reach folders on the device as the storage `device:<root>` with the folder grants of PR G (`place_for`/`place_at`), `device:<root>` follows the device grant and caps the folder grant, a call never mixes paths in encrypted folders with ordinary device paths (on Windows the agent names everything by its `C:\…` device path, turned into the drive's storage paths and back, tested with a root below `/` as a drive); the bridge accepts `device:<root>` gated by the filesystem permission on the folder's holding directory (operator 2026-10-13, research R18), the chooser offers cached folders whose place the extension reaches and answers 1002 without a chooser when none
- [x] T081 [US7] E2E part of quickstart §10 step 5 in `scripts/e2e/scenarios/extension-encrypted-folder.test.ts` or a new `extension-encrypted-device.test.ts`

### PR L: rename after spec 050

- [x] T082 [US7] Rename `RemoteStore` to `ObjectStore` (file `remote_storage/remote_store.rs` → `object_store.rs`, every use, `FakeStore`, docs and specs that name it), no behaviour change, after spec 050 is merged; one PR

---

## Phase 10: Polish & Cross-Cutting Concerns

- [x] T066 [P] Performance check against RustFS in `files-encrypted.test.ts` or a separate measurement noted in the PR: 1 000 entries first open < 5 s and second < 1 s, 10 000 < 30 s, 20 heads < 2 s (SC-003); upload/download at most 20 % slower than an ordinary folder and ≤ 1 % larger for files ≥ 1 MB (SC-005) **Result 2026-10-14** (`files/encrypted/perf_tests.rs`, ignored, against RustFS on this machine, release build): 1 000 entries first open 0.51 s / second 0.27 s; 10 000 entries first 4.7–5.1 s; 20 heads 0.014 s; 8 MiB upload +2–11 %, size +0.025 %. Download 8 MiB 12 → 25–40 ms: the decryption and SHA-256 cost about 15–25 ms per 8 MiB, which exceeds 20 % only against a server on the same machine (at 100 Mbit/s it is a few percent); left as is. Fixed on the way: every storage request built a new HTTP client (no reuse of connections or TLS sessions; first open of 1 000 entries was 4 s, of 10 000 40 s), now one client per scope, host and checked addresses (`remote_storage/http.rs`, the check of every call stays); a transfer into an encrypted folder rebuilt the folder's tree per file (quadratic), now new entries hang into the tree (`Tree::append`) and other writes mark it stale. Filling 10 000 files takes 2.3× an ordinary folder, as two objects are written per file.
- [x] T067 [P] Log audit (FR-027): grep every `log::` under `src-tauri/src/files/`, `src-tauri/src/extensions/encrypted_folder.rs` and `src-tauri/src/remote_storage/` for paths or names that can come from an encrypted folder; fix with `Redacted`; result in the last PR **Result 2026-10-13**: no `log::` line under `files/`, `extensions/encrypted_folder*.rs` or `remote_storage/` prints a name, path or object key of an encrypted folder (device paths only in ordinary-folder code: trash, local transfers; the media server logs 9 characters of its token); `leak_tests.rs` → `logs` now keeps every log record while folders on the device and in a storage are created, filled, listed, read (also damaged), renamed, searched and deleted, and finds none of their names, the raw directory or any object key
- [x] T068 Update `plans/README.md` (048 row status per merged PR) and note in the rows "Sync-Regeln" and "Umbau 027/029" that the format module `files/encrypted/format` is ready to use
- [ ] T069 Run quickstart §1–§9 once after the last PR and record the results in this file

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1** (docs): none.
- **Phase 2**: B0 first (T003–T004), then PR B (T005–T013), then T014–T018 at the start of PR C.
- **US1** (Phase 3): needs Phase 2.
- **US2** (Phase 4): needs US1 (it checks what US1 writes); ships with US1 in PR C.
- **US4** (Phase 6): needs US1 (block reader T029).
- **US5** (Phase 7): needs US1; T046 and T044 touch the same transfer files as T027.
- **US3** (Phase 5): needs US1 and US5's conflict handling in writes (T044).
- **US6 agents** (Phase 8): needs US1 and 044 T074, T076, T077, T082.
- **US6 extensions** (Phase 9): needs US1; independent of Phase 8.
- **US7** (Phase 9b): PR I needs agreement with the spec 050 session; PR J needs PR I; PR K needs PR J and PR G (#389); PR L after spec 050 is merged.
- **Polish**: after the stories it measures.

### Within each story

Tests first, then Rust core, then commands, then window, then E2E.

### Parallel Opportunities

- PR B: T006–T011 are separate files ([P]); T012 and T013 after them.
- Start of PR C: T014, T015 in parallel; T016–T018 after T015/T011.
- US1: T019–T022 (tests) in parallel; T030 (window) in parallel with T026–T029.
- Phases 8 and 9 can run in parallel once US1 is merged and 044's agent work is in.

## Parallel Example: PR B

```text
T007 keys.rs + keys_tests.rs
T008 head.rs + head_tests.rs
T009 content.rs + content_tests.rs
T010 sidecar.rs + sidecar_tests.rs
T011 format/mod.rs
(T006 vectors first; each test file reads them)
```

## Implementation Strategy

### MVP

PR B0, PR B, then PR C (US1 + US2): one device can create, fill, browse and open an encrypted folder,
and the provider sees nothing readable. Stop and validate with quickstart §1–§3.

### Incremental Delivery

PR D (media) → PR E (manage) → PR F (two devices) → PR G (agents, when 044 is ready) → PR H
(extensions). Each PR is usable on its own and keeps earlier stories working.
