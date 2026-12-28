# Tasks: Newer CLI tool versions than the tested ones

**Input**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md),
[contracts/commands.md](contracts/commands.md), [quickstart.md](quickstart.md)

Stage 1 is Claude Code, stage 2 Codex and Abacus AI. Paths below `src-tauri/src/` are written from there. Tests belong to the task that adds the
behaviour.

## Phase 1: Setup

- [x] T001 Add `pgp = { version = "0.22", default-features = false }` to `src-tauri/Cargo.toml`
- [x] T002 [P] `DESIGN.md`: the alert dialog also confirms installing an untested version

## Phase 2: Foundational (blocks every story)

- [x] T003 Optional `updates` on `VendorDefinition` in `cli_tools/catalog.rs` with the rules of data-model.md (https and
      listed host for `latest_url`, `manifest_url`, `download_url`; semver `minimum` not above the newest tested; `blocked`
      `from <= to`, never a tested version; key parses and matches the pinned 40-hex fingerprint); claude's `updates` in
      `cli_tools/catalog.json`; `scripts/cli-tools/lib/entry.ts` keeps the field and `add-version.ts` can set `minimum` and
      add a blocked range; tests in `catalog_tests.rs` and `scripts/check-cli-tools-catalog.ts`
- [x] T004 `cli_tools/rating.rs`: `tested` (listed, same artifact hash as installed), `untested`, `below_minimum`,
      `blocked { reason }`; order blocked, below minimum, tested, untested; tests

**Checkpoint**: the catalog says where to ask and every version has a rating.

## Phase 3: US4, asking the vendor (P2, needed by US1)

**Independent test**: against the stand-in host, one request per check, no identifier, none at vault open.

- [x] T005 [US4] `cli_tools/vendor_release.rs`: ask `latest_url` (client name `haex`, redirects only to listed hosts;
      accept only a plain semver release of at most 32 characters), keep `latest.json` in the vendor folder for one hour
      unless forced; a failure leaves the earlier answer; tests with `stand_in.rs`
- [x] T006 [US4] Command `cli_tools_check_updates(vendor, force)` in `cli_tools/commands_updates.rs`, registered in
      `lib.rs`, `command_list.rs` and wherever the command list is checked; emits `cli-tool-changed`; a vendor without
      `updates` makes no request; error `cli_tools.bad_answer`

## Phase 4: US1, installing an untested version (P1)

**Independent test**: a version not on the list installs from the view after the confirmation, and nothing changes before.

- [x] T007 [US1] In `vendor_release.rs`: fetch manifest and signature, verify with the catalog's key, require the asked
      version, build the artifact from `download_url` with the manifest's checksum and size; tests for good, tampered, wrong
      key, wrong version, missing platform
- [x] T008 [US1] `plan_for_host` in `cli_tools/commands.rs` (move the planning to a new file if it grows the file): an
      unlisted version only with `acceptUntested`, refused below minimum or blocked; errors `untested_not_accepted`,
      `below_minimum`, `blocked`, `signature_invalid`; without a version the newest tested one, as today
- [x] T009 [US1] A download that follows redirects only to listed hosts, in `models/download.rs`, used by the vendor
      install; test with a redirect to another host
- [x] T010 [US1] `cli_tools/selection.rs`: the file `selected`; `installed.rs` resolves it first and falls back to the
      highest complete version; install and revert write it; `uses::prune` is relative to it; `inspect` judges an unlisted
      `linux-x64` by the vendor's listed versions, not as needing AVX2; tests
- [x] T011 [US1] `status.rs`: `rating`, `newestKnownVersion`, `newestKnownRating`, `checkedAt`, `measured`; the update is
      offered for a newer installable known version; `untested` and `outdated` are replaced; regenerate `src/types/bindings`
      and adapt `src/lib/cli-tools.ts`
- [x] T012 [US1] `UntestedVersionDialog.vue` in `src/components/settings/provider/` (FR-008 text, both choices, the first
      install wording); `StatusSection.vue` gets "Check for updates" and opens the dialog; `VendorView.vue` checks on open;
      `rowState.ts` words "not tested", "blocked", "below minimum"; `de.json` and `en.json`; `scripts/check-provider-rows.ts`

## Phase 5: US2, approvals stay guarded (P1, ships together with US1)

**Independent test**: with an untested version, an asking profile holds its models back and refuses a run; an ungated one
offers them.

- [x] T013 [US2] `DelegateRuntime` in `cli_tools/runtime.rs` carries `approvals_verified`; the claude launch refuses
      `mode != Ungated && !approvals_verified` before anything starts; a blocked or too old version is not started; tests
- [x] T014 [US2] `cli_delegate_unverified_approvals` in `providers/connect.rs` names claude or abacusai only when the
      version in use is unverified and the active agent profile asks; refresh the model list when the profile or the installed
      version changes; tests
- [x] T015 [US2] The provider view shows the reason whenever the version is unverified, with "Use the newest tested
      version" (`StatusSection.vue`, `useDelegateVendor.ts`)

## Phase 6: US3, minimum and blocked (P2)

- [x] T016 [US3] The view says why a newer version is not offered and offers the newest tested one; an installed blocked or
      too old version shows the reason and the update; tests with a test catalog

## Phase 7: Polish

- [x] T017 E2E `scripts/e2e/scenarios/cli-tools-untested.test.ts`: stand-in host with a test key; check, decline,
      install, held back and offered by profile, go back
- [ ] T018 Full local CI; manual steps of quickstart.md recorded as open in this file

  Open. Not run locally: the `cargo test` and `clippy` runs without default features; the full library tests were not
  repeated after the last merge of `main`. Manual steps 1–6 of quickstart.md (real vendor account) are not yet done.

## Stage 2: Codex and Abacus AI

- [x] T019 `cli_tools/update_source.rs`: `verifier` with the kinds `openpgp_manifest`, `github_release`, `sigstore_bundle`
      and their validation; `catalog.json`, `scripts/cli-tools/lib/entry.ts`, `add-version.ts` and
      `check-cli-tools-catalog.ts` follow; tests
- [x] T020 `vendor_release.rs`: split by kind into files under 500 lines; read `latest_url` per kind; tests
- [x] T021 [US1] Codex: artifact from the release by tag and the checksum file, refused when they disagree; hosts and
      `updates` in `catalog.json`; unpack limit of R12; tests (good, sum differs, digest differs, asset missing)
- [x] T022 [US1] Codex layout (FR-017): catalog field and check in `install.rs`; tests
- [x] T023 [US1] Abacus AI: add `sigstore-verify`, `cli_tools/sigstore_root.json`; an artifact proven by its bundle, checked
      after unpacking and before the start check; tests with a real bundle fixture (good, changed program, other version)
- [x] T024 [US2] Check the three approval gates and `providers/unverified.rs` against unlisted Codex and Abacus AI versions;
      tests
- [x] T025 [US1] Views and both locale files: nothing names Claude where the vendor varies; `scripts/check-provider-rows.ts`
- [x] T026 E2E: an untested Codex version from the stand-in host
- [x] T027 Local CI; manual steps of quickstart.md for Codex and Abacus AI recorded as open. Full local CI ran on 2026-12-28; two tests outside this feature (`two_vaults_tests`, `agent_browser_operate`) failed once and passed on their own rerun. Open: quickstart.md steps 7–8 with the real vendors

## Dependencies

Phase 2 → T005/T006 → T007 → T008 → T010 → T011 → T012. T009 only needs T003. T013 to T015 need T004 and T010; US1 is not
released without them. T016 needs T011. Parallel: T001 with T002; T009 with T005.
