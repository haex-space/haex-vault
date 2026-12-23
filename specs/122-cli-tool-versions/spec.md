# Feature Specification: Newer CLI tool versions than the tested ones

**Feature Branch**: `122-cli-tool-versions`
**Created**: 2026-12-17
**Status**: Draft
**Input**: User description (operator, 2026-12-17): "We install the CLIs ourselves and never take them from the system, but the
user should be able to upgrade the version on their own when a new one exists. New models can be in it, and that must not
depend on a haex-vault release. We should only set a minimum, as T3 Code does."
**Builds on**: [094 vault CLI tools](../094-vault-cli-tools/spec.md), [007 CLI delegate](../007-cli-delegate/spec.md),
[096 Abacus delegate](../096-abacus-delegate/spec.md), [121 provider views](../121-provider-views/spec.md)
**Amends**: 094 FR-006, FR-009, FR-021, FR-022 (see "What changes in 094")

## Why

Spec 094 installs the vendors' programs into the vault, never from the host, and only versions on a list haex-vault ships
(`catalog.json`, with the SHA-256 of every file). That keeps the check independent of the vendor's server and the
containment measured. It also means that **a new Claude Code, Codex or Abacus AI version reaches a user only with the next
haex-vault release**, after a maintainer measured it. 094 names this itself under "Open risks" (who keeps the list current).
New models often arrive with a new tool version, so the user waits for us to use a model their subscription already
includes. For a feature whose point is "use the subscription you already have", that is the wrong dependency.

T3 Code shows the other shape: it asks the vendor what the newest version is, shows "behind latest", lets the user update,
and rates versions by ranges (supported, graceful, unsupported, broken) where a version outside the table is _unknown_, not
refused. This feature gives haex-vault that shape **without giving up what 094 protects**: nothing from the host, nothing
installed without the user's action, an integrity check before anything runs, and a way back.

## Clarifications

### Session 2026-12-17 (operator)

- Q: Stay independent of the system? → A: Yes. The tool is still downloaded by HaexVault into the vault, never found on
  the host (094 FR-003). Only the source of "which version" changes.
- Q: Who decides which version a user may install? → A: The user, from what the vendor publishes, above a **minimum** set
  by haex-vault. haex-vault no longer keeps a whitelist of the only installable versions.
- Q: Does it follow T3 Code's three states? → A: Yes, as **tested**, **newer than tested** and **blocked** (with a minimum
  version). A version outside the list is allowed with a notice, as T3 Code treats an unknown version.
- Q (Q1, answered): Does an untested version stay "approvals unverified" until it is listed as tested? → A: Yes. Nothing the
  user does at install time lifts it; only a list that names the version as tested does (FR-010).
- Q (Q2, answered): Are the minimum, blocked and tested lists updatable without a haex-vault release? → A: Yes. A signed
  list of version facts is fetched on request, next to the list shipped with the app (US6, FR-021 to FR-027). Everything
  that decides where a program comes from and how it is started stays in the app.

### Session 2026-12-23 (operator)

- Q: In which order is the feature built? → A: Three stages. Stage 1: Claude Code only (ask the vendor, notice for an
  untested version, verified install, go back, approvals unverified: US1, US2, US4, and of US3 the shipped minimum and
  blocked list). Stage 2: the signed list of version facts (US5, US6). Stage 3: Codex and Abacus AI. The signed list comes
  before the other vendors, because without it an untested version stays unusable under an approving posture until the
  next haex-vault release.
- Q: Is it accepted that a build without this spec uses an untested version under an approving posture (see Edge Cases)?
  → A: Yes, accepted.

## Decisions

- The catalog keeps **tested** versions with their SHA-256 (offline install, a check that does not depend on the vendor's
  server) and gains per vendor: a **minimum version**, a list of **blocked** versions or ranges with a reason, the place to
  ask for the newest version, and the **verifier** that checks a download that is not in the list.
- A version that is not in the tested list is installed only after the user confirmed a notice that says what is not known
  about it. It starts as "approvals unverified" (096 FR-010 mechanism) until shown otherwise (US2).
- The check for a newer version happens only when the user asks or opens the provider's view (121), never at vault open,
  never in the background, and it never installs anything.
- The lists come in two layers: the **shipped** list (offline baseline, in the app) and a **signed list of version facts** that
  is fetched on request, checked against a key pinned in the app and kept in the vault folder. The newer valid one wins. The
  signed list may carry only facts about versions (minimum, blocked, tested with hashes, approvals verified); it never carries
  a host, a program path, an argument or an environment variable (US6).
- Everything 094 requires of an install stays: complete-or-absent, start check, unconfirmed update with a way back, no
  self-update of the tool, containment, vault-only files.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Update to a version newer than the tested ones (Priority: P1)

Mara has Claude Code 2.1.311 installed, the newest on haex-vault's tested list. Anthropic released 2.1.330 with a new model.
She opens the provider's view (121); it asks the vendor for the newest version and shows "2.1.330 available, not tested with
HaexVault". She chooses "Update"; a dialog says what is known and unknown about this version and offers two buttons:
"Install 2.1.330" and "Keep 2.1.311". She installs. The download is verified, the start check runs, the version is in use
for new requests, and the previous version stays on disk with "Go back" until a run with the new one ended normally
(094 FR-022). The new model appears after "Refresh models".

**Why this priority**: This is the request. Without it the user waits for a haex-vault release.

**Independent Test**: With a stand-in release host that publishes a version not on the list, install it from the view,
confirm it runs, and confirm that nothing changed before the confirmation.

**Acceptance Scenarios**:

1. **Given** a newer version than the newest tested one exists at the vendor, **When** the view opens or Mara chooses
   "Check for updates", **Then** the view shows that version and that it is not tested; nothing is downloaded.
2. **Given** that notice, **When** Mara declines, **Then** nothing changes and the notice stays available.
3. **Given** the newest version is tested (it is on the list), **When** Mara updates, **Then** the dialog of 094 US3 is
   unchanged: no "not tested" wording.
4. **Given** a version is installed that way, **Then** its download was verified (FR-005), the start check passed
   (094 FR-022), and the version is shown as "not tested" in the view and in the tool's info.
5. **Given** the new version fails the start check or the verification, **Then** it is discarded, the previous one stays in
   use, and a toast names the reason (094 US3 scenario 6).
6. **Given** an update to an untested version is unconfirmed, **When** Mara chooses "Go back", **Then** the previous version
   is in use again and the new one deleted (094 US3 scenario 9).
7. **Given** both a tested and a newer untested version exist, **Then** the dialog also offers "Install the newest tested
   version (2.1.320)" so that she can pick the middle path.

---

### User Story 2 - An untested version does not weaken the approvals (Priority: P1)

The approvals of a delegate rest on the vendor's tool honoring flags the adapter relies on (for Claude Code the permission
prompt tool, for Abacus AI an ask rule, 096 D6). A new version could change that without the user noticing, and a tool call
could then run without being asked. So a version that is not on the tested list counts as **approvals unverified**: under an
approving posture (spec 083: manual or plan, and the permissive gate) the vendor's models are not offered, as 096 FR-010
already does for a vendor whose behavior is not shown. The view says why and offers the one-step way to a tested version.
A person whose profile runs the provider ungated (their own, documented choice, 083 FR-030) can use the new version.

**Why this priority**: The freedom of US1 must not turn into silent loss of the guardrail. This is the price of an untested
version, stated and not hidden.

**Independent Test**: Install an untested version; check that the picker does not offer its models under the manual posture
and says why, and that switching the profile's posture to ungated offers them.

**Acceptance Scenarios**:

1. **Given** an untested version is in use, **When** the profile's posture asks before actions, **Then** the models of that
   vendor are not offered and the view shows the reason and the action "Use the newest tested version".
2. **Given** an adapter that checks the tool's own protocol answer at the start of a run (as 096 does with the permission
   mode in `system/init`), **When** the answer does not match, **Then** the run is refused regardless of the version's
   rating.
3. **Given** the version is named as tested by a later list (shipped with a release or fetched, US6), **Then** the
   restriction disappears with that list and no action of the user.

---

### User Story 3 - A minimum and blocked versions (Priority: P2)

haex-vault sets, per vendor, the oldest version its adapter works with and may name versions that are known broken (for
example a release that drops a flag the adapter needs). The user cannot install below the minimum or a blocked version; the
reason is shown ("2.1.402: the permission prompt tool was removed"). A version already installed that falls below a minimum
raised by a later haex-vault, or becomes blocked, is shown with the reason and is not started until updated.

**Independent Test**: List a version as blocked in the catalog of a test build and see that the update dialog does not offer
it, and that an installed blocked version is not started.

**Acceptance Scenarios**:

1. **Given** the newest vendor version is blocked, **Then** the view offers the newest version that is not blocked and says
   that a newer one exists and why it is not offered.
2. **Given** an installed version below the minimum, **Then** the view says so, the models are not offered, and the update
   action is the way out.
3. **Given** no installable version is available (all blocked or the vendor is unreachable and the tested list is empty for
   this platform), **Then** the view says so with the reason and offers nothing.

---

### User Story 4 - Asking the vendor is a visible, minimal act (Priority: P2)

The check for the newest version is one small request to the vendor's own version endpoint, made only when the user opens
the provider's view or chooses "Check for updates". It carries nothing about the vault, the account or the user and a
generic client name. When the device is offline, the check says nothing, and the tested versions stay installable.

**Independent Test**: Run the view against a host that records requests; see one request per check, no identifiers, and no
request at vault open.

**Acceptance Scenarios**:

1. **Given** the vault is opened, **Then** no request to a vendor's version endpoint is made.
2. **Given** the view is opened twice within a short time, **Then** the second open uses the earlier answer (an answer is
   kept for a limited time and the time of the check is shown).
3. **Given** the device is offline, **When** Mara checks, **Then** a toast says the vendor could not be reached; the view
   keeps showing the tested versions and their update.
4. **Given** the vendor answers something that is not a plain release version (a pre-release, a malformed value), **Then** it
   is ignored.

---

### User Story 5 - Moving a version onto the tested list stays cheap (Priority: P3)

A maintainer measures a version (protocol smoke test of 007, containment measurement of 094 FR-021) with the existing
script and adds it to the tested list. This feature changes what the list means: it does not decide installability, it
decides the label and the approvals state. A list that names a version as tested (a release, or a signed list, US6) lifts
the restriction of US2 for it.

**Independent Test**: Run the maintainer script for a new version and see the catalog entry carry the checks it passed.

**Acceptance Scenarios**:

1. **Given** a version was installed untested and a later list names it as tested, **Then** its label and approvals state
   change without a reinstall (the same program, the same hash).
2. **Given** a later list names the version with a different hash than the one installed, **Then** the installed
   version is treated as untested again and the person is told why.

---

### User Story 6 - The lists follow the vendors without a haex-vault release (Priority: P2)

A maintainer measures Claude Code 2.1.330, finds that it keeps its approvals and that its writes stay in the vault folder, and
publishes a new signed list in which 2.1.330 is tested. Mara, who installed 2.1.330 two days earlier and has been unable to use
it under the manual posture, opens the provider's view. HaexVault fetches the list, checks its signature and its sequence, and
the version is now "tested": the models are offered again, with no new install and no new haex-vault. A week later a release
of the tool drops a flag the adapter needs; the maintainer publishes a list that blocks it, and Mara's view says so when she
next opens it.

**Why this priority**: Without it the answer to "when does my version become usable under approvals" is "with the next
release", which is the dependency this spec set out to remove.

**Independent Test**: Publish a signed list on a stand-in host that names an installed untested version as tested, and see the
restriction go; publish one with a bad signature, an older sequence, or a host in a field, and see it ignored.

**Acceptance Scenarios**:

1. **Given** a valid signed list with a higher sequence than the one in use, **When** the view opens or Mara chooses
   "Check for updates", **Then** the list is stored in the vault folder, used from then on, and the ratings in the view
   change accordingly.
2. **Given** a list whose signature does not match the pinned key, **Then** it is ignored and a toast says the list could not
   be verified; the previous list stays in use.
3. **Given** a list with a lower sequence than the one in use, **Then** it is ignored without a message to the user (a stale
   mirror is not an error of hers).
4. **Given** no list can be fetched (offline, host error), **Then** the shipped list, or the last valid fetched one, stays in
   use, and the tested versions stay installable.
5. **Given** a signed list that carries a field outside the allowed facts (a host, a path, an argument, a variable), **Then**
   the whole list is rejected: unknown fields are an error, not ignored.
6. **Given** the shipped list of a newer haex-vault has a higher sequence than the fetched one in the vault folder, **Then**
   the shipped one is used.

---

### Edge Cases

- **A signed list is fetched but the signing key was replaced** (rotation): the app has a second pinned key; a list signed by
  neither is ignored (FR-024).
- **The device's clock is wrong.** Nothing in the list depends on the clock; only the sequence decides which list is newer.
- **The vendor's package layout changes** (Codex's `codex-package.json` has a `layoutVersion`; its entry point could move):
  an archive whose layout this build does not know is refused, before anything is run, with the reason named.
- **The vendor changes its download host.** A host not in `download_hosts` of the vendor definition is refused; extending the
  list is a haex-vault release.
- **A verifier cannot be completed** (key not available, signature missing, bundle does not match): the install is refused for
  that version, and the tested versions remain installable. No "install anyway".
- **The vendor yanks a release** that is already installed: nothing happens to the installed copy; a later catalog may block
  it (US3).
- **A pre-release or a canary** is never offered; only the vendor's published release pointer is used.
- **Disk space**: the check of 094 (not enough space) applies to the larger download as it does today.
- **Two windows** of the same vault show the same check result; one check serves both.
- **A vault opened by an older haex-vault** whose catalog does not know the installed version: shown as "not on this build's
  list", still started if not below its minimum (094 FR-009, last sentence, unchanged). A build from before this spec cannot
  apply FR-010: its approval gate for Abacus AI does not depend on the version, so under an approving posture it treats an
  untested version as approvals-verified. This spec records that as a known exception of builds without it, accepted
  because those builds cannot be changed; a vault is not protected against it until every device runs a build with this
  spec (risk accepted by the operator, 2026-12-23).
- **Platforms with no published build** for the newer version (the vendor publishes for fewer targets): the newest version
  that exists for this platform is offered.
- **The user installs a version whose tool writes outside the vault folder** (a new temp socket, a config file). It is not
  caught before the run; the isolation level of the tool says "not measured" for an untested version (FR-009), and the
  measurement script is the way to find such a case.

## Requirements _(mandatory)_

### Functional Requirements

**Versions and sources**

- **FR-001**: Each vendor definition MUST name where the newest published version is asked (a version endpoint or a release
  list of the vendor's own), the hosts it may use, and how a download of a version is verified (FR-005). The single listing
  response MUST include enough version and platform asset metadata to decide which newest candidates are installable without
  another listing request. Adding a vendor is data plus a verifier, as 094 FR-015 requires.
- **FR-002**: The shipped catalog MUST hold per vendor a **minimum version**, a possibly empty list of **blocked** versions or ranges
  each with a short reason, and the **tested** versions (as today, with integrity data per platform).
- **FR-003**: A version MUST be installable if it is at or above the minimum, not blocked, published for this platform, from an
  allowed host, and verifiable (FR-005). "Not on the tested list" MUST NOT by itself make a version uninstallable.
- **FR-004**: The UI offers **the newest installable version** as the update, and, when that is not tested, also the newest
  installable tested version. A version is not a candidate if it is below minimum, blocked, unavailable for this platform,
  or cannot be verified. If no tested version is installable, no tested alternative is offered. The unit of choice stays
  "newest of a kind"; an arbitrary version number is not typed in by the user (the command accepts one for tests, as in 094).
  Choosing an offered version explicitly selects it as that vendor's active version in vault local state. With no explicit
  selection, request resolution keeps 094 FR-022's highest-complete-version rule. A later update or "Go back" changes the
  selected version to the version it installs or restores; no arbitrary version can be selected.

**Integrity**

- **FR-005**: A download that is not in the tested list MUST be verified before anything of it is run, with the strongest
  integrity information the vendor publishes for that version, checked by the app: for Claude Code the manifest's checksum
  with the manifest's signature (key pinned in the catalog), for Abacus AI the vendor's Sigstore bundle against the pinned
  release identity (096 research §1), for Codex the SHA-256 listed in the release's checksum file and the digest GitHub
  states for the asset (the weakness 094 names stays stated: both come from GitHub). A mismatch MUST be refused. Where a
  verifier is not available in the app for a vendor, newer-than-tested versions of that vendor MUST stay unavailable; the
  tested versions remain.
- **FR-006**: The tested list's own check (SHA-256 in the catalog) MUST stay and MUST work offline.
- **FR-007**: A download MUST come from a host of the vendor definition over a verified TLS connection; redirects to other
  hosts MUST be refused, as 094 FR-006 and the host list require.

**Notice and approvals**

- **FR-008**: Installing a version that is not on the tested list MUST need a confirmation that states, in the user's
  language: it is not tested with HaexVault, which of the checks did not run (approvals, containment), that the tool's
  approvals are treated as unverified (FR-010), and, when there is a previous version, that it can be restored until a run
  with the new one ended normally. For a first install with no previous version, the confirmation MUST state that no prior
  version can be restored. The confirmation MUST NOT be skippable by a setting.
- **FR-009**: The isolation level shown for a tool (094 FR-021) MUST say "not measured" for a version that is not on the
  tested list.
- **FR-010**: A version that is not on the tested list MUST count as **approvals unverified** for its vendor: the vendor's
  models MUST NOT be offered under a posture in which the tool must ask first, with the reason shown in the picker (120) and
  in the provider's view (121), and the way to the newest tested version offered there. The existing check of the adapters at
  the start of a run (the tool's own protocol answer must match) MUST keep refusing a mismatch for every version. The
  unverified-vendor mechanism of 096 (`cli_delegate_unverified_approvals`) MUST become per version, not per vendor. Current
  builds MUST refuse to start a version whose approval status is unknown or unverified when the posture requires approval
  checks. Older builds cannot enforce this rule for a version published after they shipped; that compatibility gap is an
  accepted risk until updated, and the feature MUST NOT claim to constrain those older builds.
- **FR-011**: A version that is below the minimum or blocked MUST NOT be started and MUST NOT be offered, with the reason
  shown; an installed one MUST remain on disk until the user updates or removes it.

**Checking**

- **FR-012**: (Refined by planning, 2026-12-23: where a vendor's listing answers only the version number, as Claude Code's
  does, the check is that one request. The manifest and its signature, which carry the platform assets, are fetched when
  the user confirms the install; a version without a program for this platform then ends as "no program for this device".)
  The check for the newest version MUST run only on the user's action or when the provider's view (121) opens,
  MUST NOT run at vault open or in the background, MUST NOT install anything, and MUST be one request per vendor. That
  response MUST include the platform asset facts needed to identify the newest installable and newest installable tested
  candidates; the app MUST NOT issue per-version listing requests.
- **FR-013**: The request MUST NOT carry anything about the vault, the account, the device or the user, and MUST use a
  generic client name.
- **FR-014**: An answer MUST be kept for a limited time (planning sets it; the default is one hour), shown with the time of
  the check, and shared by all windows of the vault. The kept answer lives in the vault folder and does not sync (094
  FR-018).
- **FR-015**: A failed check (offline, host error, an answer that is not a plain release version) MUST be a toast and MUST
  leave the previous answer and the tested versions as they were.

**Install behavior (unchanged from 094)**

- **FR-016**: Install, update, go back, the start check, the unconfirmed state, the refusal of a second update, the
  switched-off self-update of the tool, containment and the vault-only files MUST behave as in 094 (FR-007, FR-008, FR-010,
  FR-011, FR-012, FR-022) for every version, tested or not. A version installed under this spec is **unconfirmed** until a
  run ends normally, exactly as a tested update. If the first-ever install of an untested version is unconfirmed and its
  start check fails, the user MUST be offered a one-time recovery action to install the newest installable tested version
  despite there being no previous version to restore. The replacement MUST be fully verified before switching; if it fails,
  the current install remains intact. This recovery does not confirm the replacement or alter approval posture; normal
  confirmation on a successful run still applies. The second-update refusal continues to apply to ordinary updates. The
  selected version MUST be stored per vendor in vault-local state (not synced); while a selection exists, every new request
  MUST use it rather than silently resolving to a higher complete version. A successful atomic install or restore updates
  that selection; a failed or interrupted install leaves it unchanged. If no selection exists, requests continue to use 094
  FR-022's highest-complete-version rule.
- **FR-017**: An archive whose layout this build does not know MUST be refused before anything is run, with the reason
  (Codex's package layout version is checked).

**Where it shows**

- **FR-018**: The provider view (121) MUST show the installed version with its label (tested, not tested, below minimum,
  blocked), the newest known version, the time of the last check, the actions of this spec, and the reasons of FR-010 and
  FR-011. The provider row (121 FR-004) MUST show the update mark for a newer known version, tested or not, with the
  untested kind visible in its state line.
- **FR-019**: All text MUST be in `de.json` and `en.json`. A failure is a toast; the notices of FR-008, FR-010 and FR-011 are
  standing states (they stay inline as the constitution allows).

**Maintainer**

- **FR-020**: The maintainer script (`add-version.ts`) MUST keep adding tested versions with their measurements, MUST be able
  to set the minimum and to block a version with a reason, MUST write the verifier data FR-005 needs (the pinned key or
  identity), and MUST be able to produce the signed list of FR-021 from the same data, with the next sequence number. The
  signing key MUST NOT be in the repository or on a CI runner without the operator's decision (Open questions).

**The signed list (US6)**

- **FR-021**: HaexVault MUST be able to fetch a **signed list of version facts** per vendor from one place named in the app,
  and MUST use it together with the shipped list: the list with the higher sequence number wins; a shipped list with a higher
  sequence than the stored one wins over it.
- **FR-022**: The signed list MAY carry only: per vendor the minimum version, blocked versions or ranges with a reason, and
  tested versions with integrity data per platform and the checks they passed (including that the approvals were shown to
  hold). It MUST NOT carry or change a download host, a URL template, a program path, an argument, an environment variable,
  a verifier kind or a vendor. A list with any other field MUST be rejected as a whole.
- **FR-023**: The download address of a tested version MUST be built from the vendor definition shipped in the app and the
  version, never taken from the signed list (FR-022, FR-007).
- **FR-024**: A list MUST be accepted only if its signature checks against a key pinned in the app (a second key pinned for
  rotation) and its sequence is higher than the one in use. A list that fails either MUST be ignored; a failed signature MUST
  be a toast, a lower sequence MUST NOT.
- **FR-025**: The fetch MUST follow FR-012 to FR-015: only on the user's action or when the provider's view opens, one
  request, no identifiers, a generic client name, the answer kept for a limited time in the vault folder and not synced, a
  failure a toast that leaves the previous state. It MAY be the same visit as the version check. The signed list MUST be one
  JSON envelope asset containing both the canonical payload and its signature, so one fetch obtains both.
- **FR-026**: A list taken from the vault folder at vault open MUST be checked again (signature and sequence) before it is used;
  a file that fails MUST be discarded and the shipped list used.
- **FR-027**: The ratings of FR-010 and FR-011 MUST be computed from the list in use at that moment, so that a new list changes
  them without a reinstall; a later list that names a different hash for an installed version MUST rate it untested again
  (US5 scenario 2).

### What changes in 094

| 094                                                                                                                             | Now                                                                                                                                                                                                                    |
| ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| FR-009: only versions of the tested list are installed; "newer available" means a newer entry in the list; no ask of the vendor | Any version above the minimum and not blocked is installable; "newer available" comes from asking the vendor when the user asks (FR-003, FR-012). The tested list stays and carries the label and the approvals state. |
| FR-006: every entry carries the integrity information; the check does not depend on the vendor's server                         | Unchanged for tested entries. For others the check uses the vendor's integrity data at install time (FR-005).                                                                                                          |
| FR-021: a version enters the list only after a containment measurement                                                          | Unchanged for the list; a version outside it is shown "not measured" (FR-009).                                                                                                                                         |
| FR-022: every new request resolves to the highest complete version; update only to the list's newest                            | Highest complete version unless the user explicitly selected an offered installable version; then requests use that version until a later update or go-back changes the selection (FR-004, FR-016).                    |
| Open risk "who keeps the list current"                                                                                          | No longer a release blocker for the user; still how a version gets its "tested" label.                                                                                                                                 |

### Key Entities

- **Vendor definition**: as 094, plus minimum version, blocked versions, version endpoint and verifier.
- **Tested version**: a version with integrity data per platform and the checks it passed.
- **Newest known version**: the vendor's answer at the last check, with the time of the check.
- **Version rating**: tested, not tested, below minimum or blocked.
- **Active version selection**: an optional per-vendor version stored in vault-local state; it preserves an explicit choice
  of an offered update or tested alternative across requests, and is updated by install or go-back.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A version published by a vendor after the haex-vault release can be installed from the provider view in at most
  three actions (open view, update, confirm), with no haex-vault release.
- **SC-002**: No download that fails its verification is ever run, in every test run against stand-in hosts that serve a
  wrong checksum, a wrong signature, a wrong host and a changed layout.
- **SC-003**: With an untested version in use, a model of its vendor is never offered under an approving posture, in every
  run of the end-to-end scenario.
- **SC-004**: No request to a vendor's version endpoint happens without the user's action or the opening of the provider view,
  and none carries an identifier of the vault, account or user, in every test run against a recording host.
- **SC-005**: The state of every unfinished update (verification failed, start check failed, interrupted) leaves the previous
  version intact and in use; for a first-ever untested install with no previous version, the recovery in FR-016 can install
  the newest tested version without losing the current install if recovery fails.

- **SC-006**: A version named as tested by a newly signed list loses "approvals unverified" in the next visit of the provider's
  view, without a haex-vault release, and a list with a bad signature, a lower sequence or a forbidden field changes nothing,
  in every test run against stand-in hosts.

## Assumptions

- Every supported vendor publishes the integrity data FR-005 uses (Claude Code: GPG-signed manifest; Abacus AI: Sigstore
  bundle with a fixed workflow identity; Codex: checksum file plus the GitHub digest). The research of 094 (sections 1 and 2)
  and 096 (section 1) established this; planning re-checks the endpoints named in FR-001.
- The vendor's own pointer for the newest release (`latest`) is what "newest" means; a "stable" channel is not offered.
- A verifier for a Sigstore bundle and for a GPG signature in the app is a dependency decision for planning (094 chose to
  keep both out of the app and in the maintainer script). If one cannot be added, FR-005's last sentence applies to that
  vendor and the rest of this spec still holds for the others.
- The approvals restriction of FR-010 is a user-visible price of an untested version, accepted by the operator's decision to
  keep the guardrail rather than let it silently depend on the tool's version.
- Android and iOS keep having no delegates (094 FR-016).

## Not in scope

- Any use of a tool from the host, a binary path or "use existing CLI" (094 FR-003).
- Automatic or background updates and update checks at vault open.
- A "stable" channel, a typed version number, or downgrading to an arbitrary old version (only "Go back" of 094).
- Anything remote that decides where a program comes from or how it is started: hosts, URL templates, executables, arguments,
  environment variables, verifier kinds and new vendors stay in the app (FR-022).
- Verifying the approvals of an untested version by a real model turn (it would need a sign-in and use the user's quota).
- New vendors.

## Open questions for the operator

Q1 and Q2 are answered (see Clarifications). One decision remains, and it is an operator task, not a design question:

- **Q3 (default stated)**: Where is the signed list published and who holds the signing key? Default: one JSON envelope asset
  containing the canonical payload and its signature, published as an asset of a release of the haex-vault repository (one
  stable address, named in the app and allowed as a host),
  signed with an Ed25519 key that the operator keeps offline; the app pins its public key and a second key for rotation, and
  verifies with a crate the app already uses for Ed25519 (planning confirms). Rotating both keys needs an app release.

## Notes for planning

- Today every catalog entry carries a full download URL per platform. FR-023 needs the address built from a template in the
  shipped vendor definition plus the version; the catalog schema changes for that, and the signed list carries only version
  and hash.
- The signed list needs a canonical byte form to sign (sorted keys, no whitespace), a sequence number kept in the vault
  folder, and a test with the three bad lists of US6 (signature, sequence, forbidden field).
- Read `catalog.rs` first: the vendor definition has `deny_unknown_fields`, the schema number is checked, and a test runs over
  the shipped file. The new fields need a schema bump and the maintainer script (`scripts/cli-tools/add-version.ts`).
- `cli_delegate_unverified_approvals` and `unverified_vendors` are per vendor today (`providers/connect.rs`,
  `adapters/cli_delegate/mod.rs`); FR-010 makes them per installed version. Grep every caller (the picker, the settings page,
  the chat's model catalog, the agent-facing lists), not a sample.
- The check for the newest version belongs next to the existing install code (`cli_tools/install*`); it needs its own
  stand-in host in the tests like the release host the install tests already use (`stand_in.rs`).
- The Codex research (094 §2) found a plugin sync on start and the `codex-package.json` layout; a new version can change
  both. The start check and FR-017 are where a changed layout is caught; the quickstart of this feature runs an untested
  version once per vendor against the real vendor (an operator task for Abacus AI, 096 FR-015).
- Spec 121 FR-011 and FR-004 carry the UI of this feature; plan the two together and keep the state-to-text mapping of 121
  FR-005 the single place that words the version ratings and update states of this spec.
