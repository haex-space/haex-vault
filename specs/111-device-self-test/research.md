# Research: Device self-test

Decisions of the plan, with what they rest on. Checked against the code on 2026-12-05.

## R1. Who may run: the gate comes first

**Decision**: `eligibility.rs` answers one question before anything is read or run: is developer mode on (the device setting
`extensions.devMode`, `extensions/dev.rs::MODE_KEY`), and is this vault the published test vault or a declared one? The
answer is `Published`, `Declared` or `Refused(reason)`. The start command calls it first and returns the refusal without
touching the vault (FR-002, SC-003: the file is byte for byte the same). The page's visibility uses the developer-mode
setting only (FR-006); the refusal explains the vault part.

**Rationale**: One function that every entry point calls is the only way to make "nothing is read, written or run" true.
The refusal reads the declaration row, which is one read of a table that does not sync; the spec accepts that read as the
way to know (the declaration is the thing being asked about), and SC-003 compares the file around the attempt, which a
read does not change. A test hashes the file around a refused start.

## R2. The published vault: identity, fingerprint, refusals

**Decision**: The published vault is recognised by two facts that must both hold: the vault identity (the fingerprint of
its identity public key, the value `vault_id.rs` writes) equals a constant of the app, and a **content fingerprint** equals
the published one. The content fingerprint is the SHA-256 over a canonical dump (table names sorted, rows sorted by primary
key, values length-prefixed) of every **synced** table except the tables that are per device (`known_devices`, device
preferences, presence). It is not a hash of the file, because an encrypted file differs at every build (salts, page
order), and it ignores the tables that do not sync, so a run does not change it (FR-005, FR-018).

Refusing sync, link and share in it is one flag, `AppState::published_test_vault`, set at the unlock after the check, and
read in the places that start them: the sync endpoint start in `instances/session_services.rs`, the link commands
(`instances/link_vault.rs`, `sync/connection_commands.rs`), the share commands of the files and contacts, and the chat with contacts (the delivery over Nostr-Relays does not start,
and the commands that send, answer, download or probe a server refuse, because the device keys of this vault are public and
anyone could answer as this device). The inventory of
those places is the first task of the story, with a test that fails when one of them ignores the flag (SC-004: no
connection is opened).

**Rationale**: Identity alone is forgeable by copying the vault and editing a row; the fingerprint catches the edit (a copy
that differs is not the published one, the edge case of the spec). The fingerprint over a canonical dump is stable across
builds and systems, which a file hash is not.

**Alternatives**: A stored "this is a test vault" setting: rejected by the operator (FR-005). A signature over the vault:
needs a key that protects something; identity and content fingerprint are enough for this test-only artifact.

## R3. Where the published vault comes from, and the constitution

**Decision**: The encrypted file and its passphrase are **not committed**. `src-tauri/examples/build_test_vault.rs` builds
deterministic content from a public seed (identity, device names, the known entries, and the test extension installed from
its bundle), generates a fresh passphrase for that build, and prints the content fingerprint. CI checks the fingerprint
against the constant in the app and uploads the vault with its passphrase as one workflow artifact; the release attaches
that artifact. The passphrase is never written to tracked files or logs. ADR 0031 records this boundary.

**Rationale**: Principle I forbids committing passwords and encrypted secret blobs, including test credentials. Keeping the
generated passphrase with the artifact lets anyone who downloads it open the vault without putting a password in git.

## R4. Declaration and the state of the self-test

**Decision**: One migration adds three tables, all `_no_sync` (ADR 0001 exception, as ADR 0026): `selftest_state_no_sync`
(one row: declared, when, reference-device mark, the log level before a run, the active run id), `selftest_runs_no_sync`,
`selftest_results_no_sync` ([data-model.md](data-model.md)). The declaration, the reference-device mark and the results sit
in the vault file, so a copy keeps them (the edge case) and a sync never carries them (FR-007, FR-008). The migration
takes the next free number when it is written (0073 is the last on `main` today; spec 110 may add one first).

**Rationale**: The spec fixes `_no_sync` and "in the vault file". A single state row avoids a table per flag. The
reference-device mark is a device fact, and putting it in the same table keeps it out of the synced preferences.

## R5. The run engine

**Decision**: A `Suite` is a list of `Check`s; a `Check` has an id, a suite, an optional list of ids it depends on, a
deadline, and `run(ctx) -> Outcome`. `Outcome` is `Passed`, `Failed{tried, seen}`, `Skipped{reason}`,
`NotApplicable{reason}` or `Measurement{value, unit, target}`. The runner walks the checks in order, skips a check whose
dependency failed with that dependency as the reason (US1 scenario 2), enforces each deadline with `tokio::time::timeout`
and records where it stopped (FR-015), checks the developer-mode setting between checks and stops with a note when it is
off, and holds a run guard so a second start is refused with the reason (FR-019). Each result is written to
`selftest_results_no_sync` as it arrives and emitted as `selftest://progress` so the page shows it at once (US1
scenario 1). A run is not a transaction: a crash leaves a run in state `running`, which `cleanup.rs` marks `interrupted` at
the next start.

**Rationale**: It is the model of the platform probe (steps with `ok` and `detail`) extended by the two outcomes and the
dependency the spec asks for; the probe's `Step` maps to `Passed`/`Failed`.

## R6. The suites and the platform probe

**Decision**: The probe stays for CI (`HAEX_PROBE`, `platform_probe.rs`) and its steps become functions of
`selftest::suites::platform`, which the probe calls: `encrypted_vectors` (suite `vectors`), `all_files` (Android),
`speech_detection` (feature `voice`). The steps that need the app's web view (the loopback fetch, the media playing, the
frame fetch of spec 109) stay in TypeScript (`src/lib/platformProbe*.ts`); `window_checks.rs` asks the window to run a set
of them by an event and takes the steps back through a command, as the probe already does with `platform_probe_report`.
New suites: `files` (the operating system's own file calls: open, read at offsets, a link swap, the refusal on a system
without free paths), `media` (the media server's range requests, tokens), `memory` (the app's resident memory around a big
read, a measurement). Free-space checks skip with the reason and the free space (edge case).

**Rationale**: The spec says the probe's steps move into the suite (FR-012). Keeping the probe as a thin caller keeps the
CI jobs and the Windows and macOS probes working while the suite grows; one implementation of each step.

## R7. The test extension and how the app asks it

**Decision**: The app calls the test extension as **a tool of the extension** (direction A of ADR 0004, spec 018): the
extension declares the tool `selftest_run` in its manifest, the install confirms it, and the app, not an agent, invokes it
with `{runId, suite, deadlineMs}`. The host opens the extension's window when none is open (ADR 0004), which is
how a real frame is obtained. For an agent's call that window is minimized; for the self-test it is drawn behind the
active window, because a video does not play in a frame that was never drawn (measured on Linux in T052). The tool returns `{done, count}`; the results are the rows the
extension wrote. The project's extension lives in `apps/haex-selftest` of the
repository haextension and is built into a signed `.xt` with a private
key only the maintainers hold (A4). The app embeds the bundle as a resource and offers to install it through the normal install
flow when no extension delivering suites is installed (FR-011).

**Rationale**: The mechanism for "host asks an extension to do something and wait for it" exists and carries the window
handling, the deadline and the per-call gate. A new channel would duplicate it.

**Risk, checked first in the tasks**: the tool registry's per-call approval gate is built for agents. A host-initiated call
must pass the registry's path without the agent's prompt, because the person pressed start. The first task of the extension stage reads
`agent_tools/tool.rs` and `frame_request.rs` and either calls the link directly (as the registry does) or adds a host
caller with the same limits.

## R8. What an extension delivers, and why the app distrusts it (FR-011)

**Decision**: The contract is a table in the extension's own prefix, `selftest_results_no_sync`, with the columns of
[contracts/test-extension.md](contracts/test-extension.md) (`run_id`, `seq`, `suite`, `check_id`, `name`, `outcome`,
`duration_ms`, `detail`, `value`, `unit`, `target`). The app reads it with the raw connection, **validates every row**
(known outcome, text length caps, at most 500 rows and 256 KiB per run and extension, numbers finite), keeps what is valid,
reports how many rows it dropped and why, labels each result with the extension's id and name, then deletes every extension
row for the run; startup cleanup does the same for an interrupted run. Only the core copy remains, under the clearable
`self-test` kind of spec 112; the extension's other state stays under its `extension-data` kind. Text is rendered as text only (the page never uses `v-html`). Any extension can
declare the tool and table.

**Rationale**: The operator rejected a fixed identity (spec, session 3): a report is a claim anyone can forge, so labelling
by extension is information. The limits keep a hostile extension from filling the vault or the report.

## R9. The diagnostic log is the log (FR-014)

**Decision**: Every step logs through `log` with target `selftest` and the run id in the line (`selftest[run=<id>] …`), so
the existing sink writes it. A run raises the level to verbose for its duration through the same row the settings page uses
(`haex_diagnostic_log_no_sync`), stores the previous level in `selftest_state_no_sync`, and restores it at the end; if the
app ends first, verbose already ends "at the next start" (spec 098 R4), and `cleanup.rs` restores the stored level. The
report's log lines are those of the log files between the run's start and end that carry the run id or fall into its window,
read with `diagnostic_log::rotation::files_oldest_first`.

**Rationale**: No second log (spec), no second reader. The run id makes extraction exact; the window adds the lines the
run caused elsewhere.

## R10. Proving that nothing syncs (FR-008, SC-009, SC-010)

**Decision**: `sync_digest.rs` computes a digest of what the sync would send: the pending CRDT writes (the dirty-table set
and the write log of haex-crdt that the replica reads for outbound changes) and the progress vectors. The run takes it
before and after; a cell in the second that the first lacks fails the proof (see A2). A unit test runs the whole engine against a vault with a fake peer; an e2e
scenario with two devices checks SC-010 (the second device holds nothing of the run). The exact tables of the haex-crdt log
are the first thing the task reads (`haex_crdt_dirty_tables` and the change log; the sync code reads them in `sync/replica.rs`),
because the digest must cover exactly what the replica would send.

**Rationale**: The spec asks for a comparison of what the sync would send, not an inspection of the tables a run wrote,
because the guarantee has to hold when a bug writes to a synced table by mistake.

## R11. The report holds no vault content (FR-013, SC-011)

**Decision**: The report is built from typed structs, never from a free map. Environment fields come from `sysinfo`,
`hardware/`, the app's version and the web view's user agent. A check's `detail`, `tried` and `seen` are strings its author
wrote; no suite reads an entry, a password or a key (the suites read the device and the app only, the spec's own
assumption). A test seeds a vault with known secrets and runs the whole engine, then searches the report and its log lines
for them (SC-011); the log lines already hold no vault content (spec 098 FR-009).

**Rationale**: A structural rule (no entry access in suites) plus a seeded test is stronger than a filter.

## R12. Personal details out of the public report (FR-021, SC-012)

**Decision**: `report/scrub.rs` replaces, in the summary and in the file offered for a public ticket, the personal details
by the one rule of spec 117 research R9 (it is built there first): the home folder becomes `~`, the user name `<user>`,
the host and device name `<host>`, IPv4, IPv6 and MAC addresses `<address>`, e-mail addresses `<email>`; the longer of two
overlapping values first, case-insensitive on Windows paths. This spec keeps no rule set of its own. The private report
keeps the detail. A test per system seeds the strings and checks they are gone (SC-012).

**Rationale**: The values to remove are known on the device, so exact replacement is enough and cheaper than guessing
patterns; the address patterns cover what the device does not know about itself (peers in log lines).

## R13. Public ticket (FR-021)

**Decision**: The app opens `https://github.com/haex-space/haex-vault/issues/new` with `title` and `body` query parameters
through `tauri-plugin-opener`, the body being the scrubbed summary (environment and failed checks, at most about 4 000
characters so the link stays within what browsers and GitHub accept). It never submits. The page tells the person where the
saved, scrubbed report file is and that they attach it (a form cannot take a file from a link). The page shows exactly what
the link will carry before opening it.

**Rationale**: No account or token of the project is needed, and nothing leaves the device before the person submits the
form in their own browser.

## R14. Private channel (FR-022, SC-013)

**Decision**: Hybrid seal with primitives already in the build: compress the report (`flate2`), encrypt it with a random
256-bit key under ChaCha20-Poly1305 (`chacha20poly1305`), and seal that key to the project's public key with NIP-44
(`nostr` with `nip44`, an ephemeral sender key per report). The upload is one HTTPS POST (`reqwest`) of
`{v, ephemeralPubkey, wrappedKey, nonce, ciphertext}` to the mailbox endpoint; the response carries a receipt id the page
shows. A size cap and a rate limit are the server's; the app checks the cap before sending and offers to drop the log lines
or to save. Offline or a refusal changes nothing and keeps the saved report (US7 scenario 3). The project's public key is a
constant of the app, pinned by the mailbox contract.

**Rationale**: NIP-44 alone takes at most 65 535 bytes of plaintext, which a report with log lines exceeds; sealing a key
needs 32 bytes. Both primitives are already audited dependencies of the chat; composing them is a few lines, where a new
sealed-box crate would add a dependency and writing the cipher would add risk. Whoever runs the server holds only
ciphertext and the wrapped key, so it cannot read the report (SC-013).

**Dependency**: The mailbox and the key pair are built in the server's repository (spec assumption); this repository
fixes the format ([contracts/mailbox.md](contracts/mailbox.md)). Until it exists the private channel is disabled in the
page, with the reason, and the public way and the file work.

## R15. Measurements and the reference device (FR-016, SC-008)

**Decision**: A `Measurement` carries value, unit and target. The runner turns it into `Passed` or `Failed` only when the
state row says this device is a reference device, otherwise it stays `Measurement` with `judged: false` in the report. The
mark is set on the developer page (a switch with a confirmation) and stored in `selftest_state_no_sync`.

## R16. Merging reports (FR-017, SC-005)

**Decision**: `scripts/merge-selftest-reports.ts` (a `node` script, as the other `scripts/`) reads report files of schema
version 1, drops what is not a report with the file's name, and writes one table (Markdown and CSV): a row per
`suite/check`, a column per device (system, model, vault kind), cells with outcome and detail. Published and custom runs
are separate column groups. Tested with `node --test` on fixtures, including a damaged file.

## R17. The developer page

**Decision**: `SettingsCategoryId` gets `developer`; the sidebar shows it only while the developer-mode setting is on
(`useExtensionHost` reads it), and the overview of the category lists "Self-test". The switch for developer mode stays in
the extensions' settings. The page has the suites with their checks, start, live results, the environment, save report, the
two ways to share with their texts (which way fits which report, FR-023), the list of saved runs with sizes, and the
declaration with its confirmation.

## R18. Results, deletion and spec 112

**Decision**: The core tables `selftest_runs_no_sync` and `selftest_results_no_sync` and the report folder (`<vault>/selftest/`) are the clearable `self-test` kind of spec 112; `selftest_state_no_sync` is the protected kind `self-test-state`, because a deletion removes every row of every table of its kind and would end the declaration. The kind `self-test` has an owner that refuses while a run is active (`busy`).
The extension's result table is a temporary buffer: the app deletes each run's rows after harvesting them, leaving only the
core copy. Startup cleanup clears leftover buffer rows for interrupted runs; deleting one run also clears any matching
buffer rows. Deleting all results is the registry's `local_data_clear("self-test")`. Deleting one run is a `DELETE` by run id
followed by the registry's compaction
(`secure_delete`, `VACUUM`, checkpoint), so spec 112 (T024) must land first, or this spec carries its own compaction call
until it does. The diagnostic log is a separate kind and is never touched (FR-024).

## R19. Interruption and cleanup (FR-018)

**Decision**: Files a run makes go to a per-run folder under the cache folder (`LocalFolder::SelfTestScratch`, spec 112
registry); `cleanup.rs` removes every such folder at the next start, marks runs left in `running` as `interrupted` and
restores the stored log level. The published vault's content fingerprint is checked at the start and at the end of a run;
a difference is reported as a failed check and as a reason for the next start to refuse (the vault no longer is the
published one).

## Open points for the tasks

- Host-initiated call of an extension tool without the agent's gate (R7).
- Inventory of the sync, link and share entry points for the published vault's refusals (R2).
- The haex-crdt tables the replica reads for outbound changes (R10).
- Where the embedded bundle is stored in the app's resources and how its size counts against the installers.
- The endpoint and public key of the mailbox, from the server repository (R14).

## Answers to the open points (2026-12-11)

Found while writing stage A. Each answer names the file and function the code tasks cite.

### A1. Entry points that sync, link or share (R2, T004)

The refusals of the published vault go at these places. Each has one decision point, so the gate is a single check at its
start and not a scatter through the code.

| Doing                       | Where it starts                                                                                                                        |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Sync service of the session | `sync::start_for_active_instance` (`sync/service/active_instance.rs`), called from `instances/session_services.rs`                     |
| Link this vault to a device | `link_code_create`, `link_confirm` (`sync/commands/link.rs`): this vault is the host                                                   |
| Join another vault          | `link_join_start`, `link_join_resume_after_restart`, `link_join_resume_now` (`sync/commands/link.rs`)                                  |
| Server lists                | `sync_servers_set` (`sync/commands/server_lists.rs`): the lists the sync dials                                                         |
| Admit or remove a device    | `admission_decide`, `device_remove` (`sync/commands/membership.rs`)                                                                    |
| Share files                 | `file_share_save` (`files/share/commands.rs`), and serving to a peer (`files/peer/serve/`)                                             |
| Sync rules (files)          | `file_sync::service::start_for_active_instance` (`instances/session_services.rs`)                                                      |
| Chat with contacts          | `chat::peer::service::start_for_active_instance`; the session lookup of the chat commands, `chat_request_answer`, `chat_blossom_check` |

The published vault is recognised before the session services start, so the first row is a skip, not a refusal at each
network call. Stage B re-runs `grep` for `#[tauri::command]` in `sync/`, `files/`, `contacts/` and `chat/` when it wires the
refusals, because spec 110 and later specs may add entries.

### A2. What the sync would send (R10, T005)

`serve_pull(replica, &Vector::new())` alone is not a sufficient snapshot. `serve_pull_with_budget` first reads every
synced table with `scan_table_for_local_changes`, then `without_capped_rows` drops what a pull may not serve yet: every
change above the served cap (`Replica::served`, the progress held below every group parked by the inbound sync), and all
cells of a row that has both a servable cell and a cell above the cap. A local write into such a row would leave that
snapshot unchanged and be sent only later.

So the digest of stage E is a set of SHA-256 fingerprints, one per change of `scan_table_for_local_changes` for each
synced table, called as `serve_pull_with_budget` calls it but without `without_capped_rows` and without a cursor (table,
row key, column, value, hlc, device; the delete log included), taken before and after a run. It does not read the parked
groups themselves: they are received changes, kept in `sync_parked_groups_no_sync`, and never sent. The `_no_sync` tables
of the self-test are outside it by name. T041-T042 cover the state in which a parked group holds the cap.

The own contact card (`haex_contacts_own_card`) is outside it too: the app signs the card anew whenever the device list
or a relay changes, so a run next to that failed the proof without having written anything (seen in T052). The limit: a
check that wrote to that table itself would not be noticed.

Two rules keep a sync that runs next to the self-test from failing a run that wrote nothing:

- All synced tables are read in one hold of the database connection (`Database::with_connection`), so no commit falls
  between two tables and the digest is one state of the vault, not a mix of two.
- Only the cells this device wrote are in it (`ScanFilters::origin_node` is the device id). A run writes through the
  triggers of this vault, which stamp every cell with the HLC of this device; a cell an inbound apply brings carries the
  HLC of the device that wrote it, so it is not a write of the run. An inbound apply may also replace a cell of this
  device by a newer one of another device, which makes the cell leave the digest and never enter it. The proof is
  therefore "the second digest holds no cell that the first lacks" (`SyncDigest::written_since`), not equal digests. A
  delete of the run leaves a delete-log cell of this device, and a rewrite of a cell leaves a new HLC, so both count.

The limit: a write that carried the HLC of another device would not be seen. A check has no path to one, since the
checks write through the vault and not through `apply_remote_changes`.

### A3. Calling the test extension as a tool (R7, T006)

The permission prompt of the agent sits in the chat's tool pipeline (`chat/tools/permission.rs`, `always_ask`), not in
`ExtensionTool::call` (`extensions/agent_tools/tool.rs`). So the app calls `selftest_run` through an `ExtensionTool`
that it builds itself from the extension's definition (`agent_tools::defs`), with a `Links` implementation that opens the
frame of the test extension (`Links::open`), and so no prompt appears. The limits stay those of an agent call: the result is
capped at 64 KiB (`MAX_RESULT_BYTES`), and the timeout is set with `ExtensionTool::with_timeout` to the deadline of the
suite, not the 60 s default. Any installed extension that follows the published test-extension contract may be called this
way, and only while the gate of `eligibility.rs` says `Published` or `Declared`. Results remain untrusted and carry the
extension id and name, as required by FR-011.

### A4. Where the bundle of the test extension lives (R7, T007)

Its sources, their tests and the signing are in the repository haextension (`apps/haex-selftest`), where all of the
project's extensions live (operator, 2026-12-26). The signed `selftest.xt` is committed under
`src-tauri/src/selftest/bundle/` and embedded with `include_bytes!`. It is signed with a private key only the maintainers
hold: a key from a public seed, as the e2e fixtures have it (ADR 0012), would let anyone sign an update of an extension
that the app offers to install. A test checks the signature, the public key and what the manifest declares. Anyone else
writes their own test extension with their own key. The bundle adds tens of KiB to every installer and nothing else: no
tauri `resources` entry is needed.

### A5. The files the test extension streams (T048, decided 2026-12-19)

A stream opens a file of the device the extension may read (`extension_filesystem_open_stream`), and haex-vault's own
places (data, cache, logs) are never reachable for an extension (FR-049). A fixed path in the manifest does not fit every
system. So the app writes the test files of a run into a folder of the system's temporary directory
(`haex-selftest-<runId>`), passes their paths in the call's `files`, and deletes the folder when the run ends, or, for a run that was cut off, when the vault session next starts. The first
open asks the person like any other read of an extension, and the extension waits for the answer within its deadline. The
person started the run on the developer page, so the question finds them; the e2e scene allows it as
`extension-file-streams` does. Rejected: a grant the app gives the extension for the run, because it would be a second way
to give an extension a permission, with its own risks.
