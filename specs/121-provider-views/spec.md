# Feature Specification: One view per provider in Settings → AI → Providers

**Feature Branch**: `121-provider-views`
**Created**: 2026-12-17
**Status**: Implemented (live check T020 open; the "Check for update" action of FR-007 is not built, it comes with spec 122)
**Input**: User description (operator, 2026-12-17): "Adopt the provider configuration of T3 Code in haex-vault. Every provider
should be a menu; a click opens a view of its own in which everything about that provider can be configured. Check what in
T3 Code is worth taking over."
**Builds on**: [007 CLI delegate](../007-cli-delegate/spec.md), [094 vault CLI tools](../094-vault-cli-tools/spec.md),
[096 Abacus delegate](../096-abacus-delegate/spec.md), [055 extension model access](../055-extension-model-access/spec.md)
(US5, OpenAI-compatible endpoints), [083 agent profiles](../083-agent-profiles/spec.md),
[120 model picker redesign](../120-model-picker-redesign/spec.md), [023 settings app](../023-settings-app/spec.md),
[122 newer CLI tool versions](../122-cli-tool-versions/spec.md) (the update logic this feature shows)

## Why

"Anbieter" is one page with two stacked lists. The subscriptions (Claude Code, Codex, Abacus AI) are rows with a handful of
buttons each ("Reconnect", "Refresh models", a trash can, an info button, install, update, go back); what a row can do depends on
its state and has no room to grow. The OpenAI-compatible endpoints do have a page of their own (a list of models and the
capability statements of spec 055), but it cannot rename an endpoint, switch it off or change its address. There is no
way to switch a provider off without removing it, to rename it, to hide a model that clutters the picker, or to add a model
the provider has not listed yet.

T3 Code's provider settings solve this with a list of providers on the left, an on/off switch per row, and one view per
provider that holds everything about it in titled sections: status, display name, setup (where it runs, install and update),
account (sign in, change account, sign out), runtime, models. This feature gives haex-vault the same shape: **every
provider is one menu row; a click opens its own view; everything about that provider is configured there.** It takes over
from T3 Code what fits haex-vault's rules (a tool lives in the vault, never on the host; nothing updates silently) and says
plainly what it leaves out and why.

## Clarifications

### Session 2026-12-17 (operator, scope of the takeover)

- Q: Which parts of T3 Code's provider settings are taken over? → A: The shape (one row per provider with a switch, one
  view per provider), the groups **Status (with every action on the provider), Display name, Models**, the update notice on the row
  and "Add provider". See "What is taken over from T3 Code and what is not" below for every item, including the ones
  left out.
- Q: Does "Use existing CLI" or a custom binary path come along? → A: No. Spec 094 FR-003 forbids looking for a tool on the
  host. A path field would reopen exactly that, and an extra launch argument or environment variable would bypass the
  containment of 094 FR-011 and FR-020. Left out on purpose, not forgotten.
- Q: One view per provider or per vendor? → A: One view for **each thing that can be listed**: each subscription vendor
  (also while it is not installed or not connected, so that install and sign-in have a place) and each OpenAI-compatible
  endpoint. The local models keep their own page (Settings → AI → Local models) and appear as a row that opens it.
- Q: Where does the on/off switch live? → A: In the Status row of the provider's view, as its last control (operator, live check of stage F); the list row carries no control and says "switched off" in its state line.
- Q: Which of the settings are per device and which per vault? → A: Everything about the program and the sign-in stays per
  device (094 FR-018: the install does not sync, the credentials live in this device's vault folder). The display name, the
  switch and the model choices (hidden, added) belong to the provider row and the model preferences, which follow the
  scope each has today; planning confirms and records it (see Assumptions).

## What is taken over from T3 Code and what is not

| T3 Code feature                                                                                         | Here                            | Reason                                                                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------------- | ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| List of providers with a status line and version per row; the on/off switch is in the view's Status row | **Taken over** (US1)            | The shape the operator asked for.                                                                                                                                                                                            |
| One view per provider, titled sections                                                                  | **Taken over** (US2, US3)       | Same.                                                                                                                                                                                                                        |
| Status: signed in as …, plan                                                                            | **Taken over** (US2)            | Only what the tool itself reports; never guessed.                                                                                                                                                                            |
| Display name, "shown in the provider list"                                                              | **Taken over** (US2, US3)       | Also used by the model picker (120) and the profiles (083).                                                                                                                                                                  |
| Setup → Runtime: install and manage, update, remove downloaded runtime                                  | **Taken over** (US2)            | Already exist in spec 094 (install, update, go back, remove); they move into the view unchanged in behavior.                                                                                                                 |
| Setup → Environment ("device that runs this provider")                                                  | **Shown, not selectable** (US2) | A tool runs on the device that installed it (094 FR-017, FR-018). Running a provider on another device of the vault is the remote agent host (114 and its later steps), not this feature.                                    |
| Account: change account, sign out                                                                       | **Taken over** (US2)            | Changing the account is sign out, then sign in; "Sign out" drops only the connection.                                                                                                                                        |
| Models: filter, counts, favorites, hide, "enable/disable all", add and edit custom model, refresh       | **Taken over** (US4)            | Hide and add are new; refresh exists.                                                                                                                                                                                        |
| Update available notice on the row, and the version advisory with "Update now"                          | **Taken over** (US1)            | Taken as T3 Code does it: the vendor is asked when the user asks or opens the view; spec 122 defines the check, the three ratings and the confirmation for a version newer than the tested ones. It never updates by itself. |
| Add provider                                                                                            | **Taken over** (US5)            | One entry point for a vendor and for an endpoint.                                                                                                                                                                            |
| Binary path, "Use existing CLI", config directory, extra launch arguments, environment variables        | **Not taken over**              | 094 FR-003 (no host lookup), FR-011 and FR-020 (containment), operator rule "no reliance on environment variables for isolation".                                                                                            |
| Usage access (reads session history and the sign-in to show limits and reset credits)                   | **Not taken over**              | Reads files of the tool and asks the vendor with the stored sign-in; that is a data-flow decision of its own and touches 094 FR-012. Own spec if wanted.                                                                     |
| Several instances of one driver (two Claude accounts, "Instance ID")                                    | **Not taken over now**          | A vault holds one connection per vendor; model identities, profile membership (083: a provider is in exactly one profile) and extension grants are keyed to it. A later spec can lift this.                                  |
| "Applying settings for All projects on <environment>" scope bar                                         | **Not taken over**              | haex-vault has no projects; provider settings are for the vault (and, for the program and sign-in, this device).                                                                                                             |
| ACP registry, CLIProxyAPI hub, HTTP quota sources, custom ACP commands                                  | **Not taken over**              | Drivers haex-vault does not have.                                                                                                                                                                                            |
| Custom composer options per provider                                                                    | **Not taken over**              | The reasoning levels come from the model (012, 120).                                                                                                                                                                         |
| Accent color per provider                                                                               | **Not taken over**              | Providers have a fixed mark in 120 (Assumptions: no custom provider icons or colors).                                                                                                                                        |
| Moving models up and down by hand                                                                       | **Not taken over**              | The order is the provider's; favorites come first (120 "Not in scope": no drag-to-reorder).                                                                                                                                  |
| Status dot by tone (ready, warning, error, disabled, neutral) with a headline and a detail line         | **Taken over** (US1, FR-005)    | Same five tones on the row and in the Status section; the detail line carries the reason.                                                                                                                                    |
| Account e-mail hidden until revealed                                                                    | **Taken over** (FR-009)         | Cheap and avoids showing an address on a shared screen.                                                                                                                                                                      |
| Unknown driver kept as a read-only "Driver" row with its configuration preserved                        | **Taken over** (Edge Cases)     | Matches "settings written by a newer build are kept untouched".                                                                                                                                                              |

## User Scenarios & Testing _(mandatory)_

### User Story 1 - See every provider as a menu row and open its view (Priority: P1)

Mara opens Settings → AI → Providers. She sees one row per provider: Claude Code, Codex, Abacus AI (those this device can
run, connected or not), each OpenAI-compatible endpoint she added, and a row for the local models. Each row has the
provider's icon, its name, one line of state ("Version 2.1.311 · Connected", "Not installed · 192 MB download", "Not
signed in", "Reachable · 14 models") and a chevron. A small mark on the row says an update is available. She
clicks a row and the provider's own view opens in the same tab, with a back arrow to the list.

**Why this priority**: This is the structure the operator asked for. Every other story fills the view.

**Independent Test**: Open the page with one connected subscription, one not installed and one endpoint; check one row each
with the right state line; click each and see its view; use the back arrow to return.

**Acceptance Scenarios**:

1. **Given** the three subscription vendors, one connected, one not installed and one installed but not signed in, **When**
   Mara opens the page, **Then** each has a row with the state line of its state and no row has a button or a switch:
   all actions are in the view.
2. **Given** an endpoint was added, **Then** it has a row with its display name and the state of its last model read.
3. **Given** Mara clicks a row, **Then** that provider's view opens in the same tab; the back arrow, the tab's history and
   the keyboard (Backspace/Alt+Left, as everywhere in settings) return to the list.
4. **Given** a newer tested version of an installed tool exists (094), **Then** its row shows the update mark; nothing is
   updated.
5. **Given** a provider is switched off, **Then** its row says so in the state line, and the rest of the row stays
   readable.
6. **Given** the device cannot run CLI delegates (phone, 094 FR-016), **Then** the vendor rows are not listed; the notice
   "not on this device" appears as it does today, and endpoint rows work as everywhere.

---

### User Story 2 - Configure a subscription provider in its view (Priority: P1)

Mara opens the view of Claude Code. From top to bottom she finds: a header with the icon, the name and the installed
version and its rating (with a notice and an "Update" action when a newer version is known, spec 122); **Status** (signed in as …, plan, where the tool reports them; or "Not signed in"), a row that also carries every action on the provider (install with its progress, cancel, update, go back, connect, sign out, remove) and is followed by **Environment** ("This device") and the isolation level;
**Display name** (a field that shows the default as placeholder); and **Models** (US4). The provider's on/off switch is the last control of the Status row.

**Why this priority**: Without this the menu rows lead nowhere, and the buttons that exist today would have no home.

**Independent Test**: In a vault with Codex not installed, open its view, install, sign in, rename, sign out, remove, and
check after each step that the view and the row show the new state.

**Acceptance Scenarios**:

1. **Given** the tool is not installed, **Then** the view shows the install action with the size of the download, and the
   account and models sections say that the program must be installed first, with no sign-in action.
2. **Given** an install is running, **Then** the view shows its progress and a cancel action, and the action buttons that
   would collide with it (update, remove, sign out) are disabled until it ends (094 FR-010, FR-022).
3. **Given** the tool is installed and the provider connected, **When** Mara wants another account, **Then** she signs
   out and signs in again; the view offers no separate reconnect.
4. **Given** a connected provider, **When** Mara chooses "Sign out" and confirms, **Then** the stored credentials are gone,
   the program stays installed, the row says "Not signed in" and the chat no longer offers the models of this provider;
   its models, grants, default model, profile membership and favorites are kept for the next sign-in (FR-010).
5. **Given** the tool is installed, **When** Mara chooses "Remove" and confirms, **Then** the program and the connection are
   removed as the trash button does today (094 US4).
6. **Given** an update was installed and is not confirmed yet, **Then** the view offers "Go back to the previous version"
   exactly as 094 US3 describes, and refuses a second update (094 FR-022).
7. **Given** Mara types a display name and leaves the field, **Then** the name is saved without a button, shown in the
   list, in the model picker (120) and in the page of the profile the provider belongs to; clearing the field restores the
   default.
8. **Given** the approvals of a vendor are unverified (`approvals_unverified`, today a line under the row), **Then** the
   same sentence stands in the view, in the Status section, for as long as it is true.
9. **Given** the view shows the agent profile the provider is a member of (083), **When** Mara clicks it, **Then** the page
   of that profile opens; the view does not change the membership.

---

### User Story 3 - Configure an OpenAI-compatible endpoint in its view (Priority: P2)

The view of an endpoint has the same frame: header with icon and name, **Status** (reachable or not, how many models, when
they were last read), **Display name**, and **Connection** (address, and the access key as a write-only field: it shows
whether a key is stored, never the key). A changed address or key is saved when the field is left, followed by a read of
the models. Below come **Models** (US4) and a "Remove" action. The switch in the Status row works as in US2.

**Why this priority**: Endpoints already have a page; this brings them into the same frame and closes the gaps (rename,
switch, change address or key) so that no provider needs a remove-and-add to be corrected.

**Independent Test**: Add an endpoint with a wrong address, correct the address in its view, and see the models appear
without removing the endpoint.

**Acceptance Scenarios**:

1. **Given** an endpoint, **When** Mara changes its address, **Then** the models are read from the new address; on failure
   a toast says why and the old models stay listed. The address stays stored, so the person corrects it in place; the
   status line shows the number of models, as the row does (a last-read outcome is not stored, so there is no separate "not
   reachable" state).
2. **Given** a stored key, **Then** the row says a key is stored and offers an empty "New key" field that replaces it when
   it is left or confirmed with Enter; the key is never displayed or copied out; "Remove key" is offered for a server that
   needs none.
3. **Given** an endpoint was renamed, **Then** its name changes everywhere it is shown (list, picker, extension grant
   lists, profile page) without changing its identity: extension grants and profile membership are kept.
4. **Given** the endpoint's capability statements of spec 055 FR-019 (images, effort levels), **Then** they stay in the
   Models section, unchanged.

---

### User Story 4 - Choose which models a provider offers (Priority: P2)

In the Models section Mara sees every model the provider listed, with a filter field, the counts (models, favorites, hidden),
a star per model (the favorites of 120), a switch per model (shown or hidden in the picker), "Enable all" / "Disable all", a
"Refresh models" action and an "Add model" action. The models are one list whose order never
changes with a star or a switch. A hidden model does not appear in the model picker or its search
(120), nor in the model lists of extensions and agents; it is not deleted and a refresh does not bring it back. "Add model"
takes a model identifier the provider has not listed yet (a new model before the next refresh, a model an endpoint serves
without listing it) and an optional display name; an added model is offered like a listed one and can be edited and removed again. For
an added model of an endpoint Mara can state the same capabilities as for a listed one (images, effort levels, 055 FR-019).

**Why this priority**: The picker (120) gives favorites; this removes the models nobody wants and covers the gap between a
new model and the next refresh.

**Independent Test**: Hide one model of a provider and see it gone from the picker, add a custom model id and see it in the
picker, refresh, and see both choices kept.

**Acceptance Scenarios**:

1. **Given** a provider with models, **When** Mara switches one off, **Then** it disappears from the picker and the search
   at once, and a chat already using it keeps working until the model is changed.
2. **Given** a hidden model, **When** the provider's list is refreshed, **Then** the model stays hidden, also if the
   provider reports it again.
3. **Given** Mara adds the identifier of a model, **Then** it is offered under that provider; if the provider rejects it at
   the first use, the error is shown like any model error (toast), and the model can be removed.
4. **Given** a model that a refresh no longer lists, **Then** a hidden state is kept (so it is still hidden if the provider
   lists it again later), and an added model is kept.
5. **Given** every model of a provider is hidden, **Then** the provider has no entry in the picker's rail (120 FR-003), and
   its view says that all models are hidden.
6. **Given** a favorite (120 FR-015) is hidden here, **Then** it is not listed and not removed from the favorites list
   (120 FR-017), and shows again when the model is shown again.

---

### User Story 5 - Add a provider from one entry point (Priority: P3)

At the end of the list a row "Add provider" offers the vendors that are not connected yet on this device and "OpenAI-compatible
server". A vendor leads to its view with install and sign-in ready; the endpoint opens a short form (name, address, optional
key). Nothing is created before the person confirms; the new provider's view opens when it exists.

**Independent Test**: Add an endpoint through the row; the new row and its view appear and the endpoint's models are read.

**Acceptance Scenarios**:

1. **Given** all vendors are connected, **Then** the row offers only the endpoint.
2. **Given** a vendor that is not installed, **When** Mara chooses it, **Then** its view opens at the install action and
   nothing is stored until she installs or connects.
3. **Given** an endpoint is added with a wrong address, **Then** it is created, its status says "not reachable" and a
   toast says why, as today (the provider is always inserted; the refresh error is reported, 055).

---

### User Story 6 - The same in the settings search and for agents (Priority: P3)

Each provider view is a registered settings location: the settings search finds it by name and by the keywords of today's
page; an agent can open it with the window-manager action the registry already offers (`ai.providers.provider`), and the
writes of this feature (switch, display name, hide and add model, sign out, change address or key) are catalog actions,
classified like the existing provider writes (spec 020 FR-024): connect, sign out, remove and replace key are guardrails;
switch, display name and model choices are not.

**Independent Test**: Search for "Codex" in the settings search and open the view; run the check script of the settings
registry and see the new locations covered.

**Acceptance Scenarios**:

1. **Given** the settings search, **When** Mara types a provider's name, **Then** the result opens that provider's view.
2. **Given** an external agent with the right to change settings, **When** it asks to switch a provider off, **Then** it
   runs the catalog action; asking to sign out, remove, replace a key or connect needs the user's approval as today.

---

### Edge Cases

- **A provider is switched off while a chat uses one of its models.** The running turn finishes; the next send says the
  provider is switched off and offers the model picker; nothing is deleted. An extension job on its model fails with the
  same reason and writes the job log line of 055 FR-038.
- **Extension grants and profile membership of a switched-off provider** are kept and dormant; switching on restores them
  without asking again.
- **Switching off the only provider with models.** Allowed; the chat shows the "no models" hint of today and points to this
  page.
- **A tool is removed from outside the app** (the program file is gone): the view shows "Not installed", the connection is
  kept as 094 handles a missing program; the install action repairs it.
- **Sign out while a request runs.** Refused with a toast until the run ends (as remove and update, 094 FR-010).
- **Two windows of the same vault** show the same state: a change in one is shown in the other (the rows and views read
  the same stores and refresh on the existing change events).
- **A display name that is empty or only spaces** restores the default; two providers with the same display name are
  allowed (they keep distinct identities) and the picker shows them as it does for equal model names.
- **Very long names** are truncated with the full text on hover or focus; the row keeps its height.
- **Offline**: install, sign-in, refresh and a changed address fail with a toast; the switch, the name and the model choices
  work.
- **A device where a vendor's tool cannot run** (platform not in the catalog, 094 FR-013) shows the vendor's row with that
  reason and a view without install or sign-in actions.
- **Settings written by a newer build** (a field this build does not know) are kept untouched and not shown.

## Requirements _(mandatory)_

### Functional Requirements

**List (US1)**

- **FR-001**: The "Providers" page MUST list one row per provider: each CLI vendor this device can run (installed or not,
  connected or not), each OpenAI-compatible endpoint, and one row for the local models that opens the existing page.
- **FR-002**: A row MUST show the provider's icon (the one the model picker uses, 120 FR-004), its display name, one line
  of state and a chevron (no switch: it lives in the view's Status row, FR-013); a row MUST keep its height in every state, as the
  delegate row does today.
- **FR-003**: Clicking a row MUST open that provider's view in the same tab, with a back arrow to the
  list. The row MUST NOT carry install, sign-in, refresh or remove buttons: every action lives in the view.
- **FR-004**: The row MUST show a mark when a newer installable version of an installed tool is known (122 FR-003, tested or not), and MUST NOT
  update anything by itself (094 FR-008).
- **FR-005**: The state line MUST come from one function that maps the provider's state to a text key, so that a row and
  the header of the view always say the same; it MUST carry one of five tones (ready, warning, error, switched off, neutral), shown as a dot, and a detail line with the reason; it MUST cover at least: not installed (with size), installing, installed not
  signed in, connected (with version), update available (tested), update available (not tested, 122), approvals unverified, not reachable, switched off, reachable (with model count).

**Subscription view (US2)**

- **FR-006**: A CLI vendor MUST have a view while it is not installed and not connected; the view's actions then are
  install, and (after install) connect.
- **FR-007**: The view MUST have the groups Status (with Environment as its second row), Display name and Models, in this
  order, under a header with icon, name, version and a "Check for update" action. Every action on the provider itself
  (install, cancel, update, go back, connect, remove; from Stage C also sign out, FR-010) MUST sit in the
  Status row at the top, not in a group or row of their own (operator, 2026-12-17). An action that does not apply in the
  current state (sign-in while not installed) MUST be absent, and the state line says why.
- **FR-008**: Every action that exists on the delegate row today (install, cancel install, update, go back, remove program
  and connection, connect, refresh models, the isolation level, the approvals-unverified notice, the
  not-on-this-device notice) MUST exist in the view with the same behavior, guardrails and confirmation questions; none
  may be lost.
- **FR-009**: The status MUST show "Signed in as …" and the plan only when the tool reports them; it MUST NOT infer them.
  The e-mail address MUST be hidden until the person reveals it (click or key), and hidden again on request, because a
  settings page is often shown on a screen others can see.
  Planning checks what each vendor's tool reports (research item) and records it.
- **FR-010**: "Sign out" MUST clear the connection credentials HaexVault stores (the provider row's credentials and, for
  Abacus AI, its entry of the password manager) and nothing else, and ask for confirmation. The installed program, the
  provider row and its id, its models and everything that names one of them (grants, default model, profile membership,
  favorites) MUST be kept; only removing the provider deletes them (FR-019). A signed-out provider MUST NOT offer a model,
  as a switched-off one (FR-013). The tools keep no sign-in of their own (every run gets a disposable configuration folder,
  094 FR-011), so nothing outside the vault is touched (094 FR-012). It MUST be refused while a request or a sign-in of
  this vendor is running. A connected provider offers no separate reconnect or account change: that is sign out, then sign
  in (operator, 2026-12-22).
  Amended by spec 128 FR-006: with several accounts of a vendor, sign out and remove are about one account, and a second
  account is added through "Add provider".
- **FR-011**: The header MUST show the installed version with its rating (tested, not tested, below minimum, blocked; spec
  122), the newest version known and the time of the last check, a "Check for updates" action, and, when a newer
  installable version is known, an "Update" action. The check also runs when the view opens and never at vault open or in
  the background; it never installs anything; an update to a version that is not tested needs the confirmation of 122 FR-008.
  The reasons of 122 FR-010 and FR-011 (approvals unverified, below minimum, blocked) MUST stand in the Status section for as
  long as they are true. A failed check is a toast and leaves the previous answer.
- **FR-012**: Environment MUST read "This device" and MUST NOT be a choice (see the table).

**Common provider settings (US1 to US3)**

- **FR-013**: Every provider MUST have an **enabled** state, on by default. A provider that is switched off MUST NOT be
  offered by the chat's model catalog, the model picker (120), the model lists of extension grants (055) or the model
  list an agent reads (021), and MUST NOT be started or contacted; its sign-in or address, its models and its extension
  grants and profile membership MUST be kept and become effective again when it is switched on.
- **FR-014**: Every provider MUST have an optional **display name**. Empty means the default (vendor name, or the name the
  endpoint was given). The display name MUST be used wherever the provider's name is shown to a person; the provider's
  identifier, and every grant and membership keyed to it, MUST NOT change.
- **FR-015**: A setting in a view MUST apply on selection or when its field is left, without a save button; an error is a
  toast, never an inline line, except a wrong input under its field (constitution: ui-feedback).
- **FR-016**: Text fields that take an address MUST validate it as the add form does (scheme, host) and show a wrong input
  under the field.

**Endpoint view (US3)**

- **FR-017**: The endpoint view MUST offer to change the display name, the address and the access key; a change of address
  or key MUST be followed by a read of the models; a failed read MUST keep the previous models and say why.
- **FR-018**: The access key MUST be write-only in the view: it MUST NOT be displayed, copied or put in a log, a toast or a
  settings export; the view shows whether a key is stored. How the key is stored stays as it is today (planning
  confirms it against the credentials rule of 048).
- **FR-019**: Removing a provider of any kind MUST remove everything
  that belongs to it in the same transaction: its model rows, the extensions' grants and denials for its models (installed
  and development versions), the default model of an extension when it was one of them, the provider's and its models'
  membership in agent profiles, and its models among the favorites. Chat history stays; a thread that used a model still
  names it. The removal is a synced delete. Removing an endpoint MUST keep asking for confirmation and MUST
  say that extension grants and profile membership for its models are removed with it. A place added by a
  later stage that names a model (stage E's hidden models) is cleaned the same way.

**Models (US4)**

- **FR-020**: The Models section MUST list every model the provider listed, with a filter field, the counts of models,
  favorites and hidden models, a favorite star per model (the same favorites as 120 FR-015, one list), a per-model switch
  (shown or hidden), "Enable all" and "Disable all" for the listed models, a "Refresh models" action and an "Add model"
  action. The models MUST be one list, without groups, ordered by name; starring, hiding or showing a model MUST NOT move
  it. What a model produces (text, image, video, audio, other) is a badge on its row, and a set star is yellow (revised by
  the operator 2026-12-26; before, favorites came first, then the kinds, then the hidden models as groups).
- **FR-021**: A hidden model MUST NOT be offered in the picker, in the search, in an extension's model list or in an agent's;
  it MUST remain usable by a running chat until that chat changes its model, and MUST NOT be deleted from the stored model
  list.
- **FR-022**: Hidden state and added models MUST survive a model refresh, a restart and a re-sign-in; a hidden model that a
  refresh no longer lists MUST stay recorded as hidden.
- **FR-023**: An added model MUST have an identifier (required, unique within the provider) and an optional display name; it
  MUST be offered like a listed model; for an endpoint, the capability statements of 055 FR-019 MUST be available for it. A
  listed identifier that is added again MUST be refused with a message under the field. An added model MUST be editable
  (name, and for an endpoint its capability statements) and removable; a removed model MUST also leave the favorites
  list.
- **FR-024**: The picker's rail (120 FR-003) MUST omit a provider whose models are all hidden or which is switched off; a
  favorite of a hidden model MUST be skipped and kept (120 FR-017).

**Add provider (US5)**

- **FR-025**: The list MUST end with "Add provider", offering the vendors not yet connected on this device and
  "OpenAI-compatible server"; adding an endpoint MUST use the existing add action and report a model read error as a toast
  while still creating the provider (as today).
  Amended by spec 128 FR-009: every vendor this device supports is offered, connected or not.

**Registry, actions, i18n (US6)**

- **FR-026**: The route `ai.providers.provider` MUST address both a stored provider (by id) and a vendor that has no stored
  provider yet (by vendor key), so that a not-yet-connected vendor has a view; the registry, the settings search and
  `wm.app.open` MUST cover the new locations and the check of the registry (`pnpm check:settings`) MUST be extended to
  them.
- **FR-027**: Every write of this feature MUST be a catalog action with the guardrail classification stated in US6; the
  ones that exist (`settings.delegate.*`, `settings.servers.*`) MUST be reused or extended, not duplicated.
- **FR-028**: All text MUST be in `de.json` and `en.json`, in the vocabulary of the project ("Anbieter", "Abo", "Sitzung";
  never a bare "Relay"; user-facing product name "HaexVault").
- **FR-029**: The list and the view MUST work on a compact window (phone): the view is a single column, the sections stack,
  and no action depends on hover.

**Design and tests**

- **FR-030**: The list row and the view's section layout MUST reuse the existing settings building blocks (group, row,
  field wrapper, select, switch); a block that is missing (a menu row with a state line and a chevron) MUST be
  added to the shared components and to `DESIGN.md` in the same change, not built inside the page (constitution: ui-design).
- **FR-031**: The mapping from provider state to row state line, the visibility rule for models (enabled provider, hidden
  models, added models, favorites) and the sign-out/refusal rules MUST be pure functions with a check script that needs no
  browser; the main flows (open a view from the list, rename, switch off and see the picker lose the models, hide a model,
  add a model, sign out) MUST have an end-to-end scenario, which carries enough diagnostics to name what it saw (project
  rule: tests carry diagnostics).

### Key Entities

- **Provider**: where models come from: a CLI vendor, an OpenAI-compatible endpoint, the local models. Has an identity, a
  display name (optional), an enabled state, and, depending on kind, a connection (account, or address and key).
- **CLI tool**: the vendor's program in this device's vault folder with an installed version, an optional unconfirmed update
  and an isolation level (094).
- **Model**: an entry offered through a provider; listed by the provider or added by the person; shown or hidden.
- **Provider view**: the page of one provider with the sections above.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: From the list, every action that touches one provider (install, update, sign in, sign out, rename, switch,
  change address, hide or add a model, remove) is reached in at most two clicks: the row, then the control.
- **SC-002**: No action of today's delegate row or endpoint page is missing in the new views (checked line by line against the
  old components before they are deleted, FR-008).
- **SC-003**: A provider can be switched off and on again without any loss: after the round trip its sign-in or address, its
  models, its extension grants and its profile membership are exactly as before, in every test run.
- **SC-004**: An endpoint with a wrong address can be corrected in its view, and its models appear, without removing it.
- **SC-005**: A hidden model never appears in the picker, the search, an extension's list or an agent's list in any run of
  the end-to-end scenario, and reappears after being shown.
- **SC-006**: The view of a not-yet-installed vendor is reachable from the list and from the settings search and lets a
  person install and sign in without leaving it.
- **SC-007**: The list and a view are fully operable with the keyboard alone and by touch on a compact window.
- **SC-008**: The state mapping, the model visibility rule and the sign-out refusal rules are covered by a check that runs
  without a browser, and the main flows by an end-to-end scenario.

## Assumptions

- The delegate programs, their install, update, go-back and removal, and the connect flows stay as spec 094, 007 and 096
  define them; this feature moves their controls and adds the sign-out action, nothing in their behavior.
- There is no enabled flag, display name override or per-model visibility in the provider storage today. Planning decides
  where they live (the provider row and the vault preferences) and records the sync scope; the default is **vault-wide
  and synced for the enabled flag, the display name and the model choices** (a person's choice follows them), while
  everything about the program and the sign-in stays per device. If a provider exists on one device only, its settings are
  simply not shown on the others, as with favorites in 120.
- A "plan" or "account" line in the status exists only for vendors whose tool reports it; Abacus AI signs in with an e-mail
  address (096) and may show it. Where a tool reports nothing, the line is left out.
- The model list for a CLI vendor comes from the existing refresh (012); "Add model" is for a model the list lacks.
- Reading "reachable" for an endpoint reuses the result of its last model read; no new probe runs when the list opens.
- Spec 083 keeps deciding which profile a provider belongs to; this feature only links to it.
- The visual look follows `DESIGN.md` and the shared settings components; the T3 Code screenshots are a model for the layout,
  not for colors or sizes.

## Not in scope

- Running a provider on another device of the vault (spec 114 and its later steps), and a choice of "environment".
- A binary path, "use existing CLI", a config directory, launch arguments and environment variables (see the table).
- Usage and limit display ("usage access") and reset credits.
- Several connections of one vendor in one vault.
- Re-ordering models by hand (the order is the provider's, favorites come from 120).
- Changes to how models are listed, loaded or capability-detected (012), to the local models page, to the model picker
  itself (120) beyond the visibility rule of FR-021 and FR-024, and to agent profiles (083).
- New vendors.

## Notes for planning

- Read `DESIGN.md` first and run `/speckit-design-plan` and `/speckit-reuse-plan`: candidates to reuse or extend are
  `DelegateRow.vue`, `ConnectDelegateProvider.vue`, `ModelServersView.vue`, `ModelServerView.vue`, `SettingsGroup`,
  `SettingsField`, the sign-in and e-mail dialogs and `useCliTools`; the new block is the menu row.
- `ProvidersView.vue` stacks the two lists today and `ConnectDelegateProvider.vue` holds all per-vendor state in six
  reactive maps keyed by vendor; the view per vendor is the natural place to split that state per component.
- The route `ai.providers.provider` exists and takes a provider id; FR-026 widens its parameter. Check the registry, the
  `LOCATION_PATHS` table of `scripts/check-settings.ts` and the tab history code for a vendor key that is not a UUID.
- The enabled flag has to be honored at every place that lists or starts a provider: the chat model catalog, the picker,
  the extension model access lists (055), the agent-facing lists (021), the model-job source (`model_jobs/model_source.rs`)
  and the voice and speech model users. Grep every call site, not a sample (project rule: every call site).
- Sign-out needs a backend command that clears the vendor's stored credentials and the tool's sign-in files inside the
  vault's home folder without removing the program; check `src-tauri/src/providers/connect*.rs` and
  `delegate_credential.rs` for what removal does today.
- Research item: what each tool reports about the signed-in account and plan (Claude Code, Codex, Abacus AI) under the
  containment of 094; record it in `research.md` before FR-009 is built.
- The old components are deleted in the last stage, after the line-by-line check of SC-002; one pull request per stage,
  the removal last.
