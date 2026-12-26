# Feature Specification: Several accounts per provider

**Feature Branch**: `docs/128-provider-accounts`

**Created**: 2026-12-26

**Status**: Draft

**Input**: User description (operator, 2026-12-26): "außerdem sollte es möglich sein, mehrere accounts bei einem provider
haben zu können"

## What exists today

- An **OpenAI-compatible server** can be added any number of times, also with the same address and another key. Two
  accounts of such a service already work as two providers.
- A **subscription vendor** (Claude Code, Codex, Abacus AI) has exactly one connection per vault. Spec 121 left several
  accounts out on purpose ("A later spec can lift this"). This spec lifts it.
- A model's identity already contains the id of its provider, not the vendor. Favorites, hidden models, extension grants
  and the membership in an agent profile therefore already tell two accounts apart.
- What assumes one account is everything that looks a connection up **by vendor**: signing in overwrites the existing
  connection, signing out clears every connection of the vendor, removing the program deletes one of them, the
  credential of Abacus AI is found by the vendor's tag, and the settings show one row and one view per vendor.

## Decisions

- **An account is a provider of its own.** It has its own name, sign-in, on/off switch, models, favorites, hidden models,
  grants and profile. Nothing is shared between two accounts except the program.
- **The program belongs to the vendor.** Claude Code is installed once per vault and device (spec 094); every account of
  the vendor runs with it.
- **Accounts are never merged by themselves.** Today, connections that two devices made at the same time are reduced to one
  for Abacus AI, and the others are ignored for Claude Code and Codex. With several accounts allowed, HaexVault cannot
  know whether two connections are the same account, so both stay and the person removes the one they do not want.

## Clarifications

### Session 2026-12-26 (operator)

- Q: One row per account in the settings list, or one row per vendor with the accounts inside? → A: One row per account,
  with the vendor's icon and the account's name, the same as for servers.
- Q: What happens when an account's usage limit is reached? → A: The error is shown and nothing else changes. HaexVault
  switches neither the model nor the account; the user does that.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Connect a second account (Priority: P1)

Mara has a private Claude subscription in her vault and gets one from work. She chooses "Add provider" and "Claude Code",
signs in with the work account and names it "Claude work". Both accounts are listed, and the private one is unchanged.

**Why this priority**: it is the request itself.

**Independent Test**: connect two accounts of one vendor, send a message with a model of each, and check that each request
used the sign-in of its own account.

**Acceptance Scenarios**:

1. **Given** a connected vendor, **When** Mara opens "Add provider", **Then** the vendor is offered there although it is
   connected.
2. **Given** the sign-in of a second account succeeds, **Then** a second provider exists with its own models, and the
   sign-in, models and settings of the first are unchanged.
3. **Given** the sign-in is cancelled or fails, **Then** no second provider exists and the first is unchanged.
4. **Given** two accounts, **When** a chat uses a model of one, **Then** the request runs with the sign-in of that
   account, also while a chat with the other account is running.

---

### User Story 2 - Tell the accounts apart (Priority: P1)

In the model picker Mara sees two entries with the Claude icon, "Claude Code" and "Claude work", each with its own models.

**Why this priority**: without it a person sends private content through the work account by mistake.

**Independent Test**: with two accounts of one vendor, find the account's name in every place that names a provider.

**Acceptance Scenarios**:

1. **Given** a second account without a name of its own, **Then** it is shown with the vendor's name and a number that no
   other account of the vendor has.
2. **Given** a model that both accounts offer is a favorite in both, **When** favorites or search results are shown,
   **Then** each entry names its account.
3. **Given** a profile page or the model grants of an extension, **Then** each account is listed under its own name.

---

### User Story 3 - Sign out or remove one account (Priority: P1)

Mara leaves the company and removes "Claude work". Her private account and the program stay.

**Why this priority**: today both actions work by vendor and would also hit the other account.

**Independent Test**: with two accounts, sign out and then remove one; the other answers a message afterwards.

**Acceptance Scenarios**:

1. **Given** two accounts, **When** Mara signs out of one, **Then** only its stored sign-in is gone.
2. **Given** two accounts, **When** she removes one, **Then** its sign-in, models and everything that names them are gone,
   and the program stays installed.
3. **Given** two accounts, **When** she removes the program, **Then** the question before it names every account that
   cannot be used on this device without it.
4. **Given** a request of one account is running, **When** she signs out of the other, **Then** it is not refused.

---

### User Story 4 - The accounts on every device (Priority: P2)

Both accounts appear on Mara's other linked devices as one account does today.

**Independent Test**: connect one account on each of two devices before they sync; after the sync both devices list both.

**Acceptance Scenarios**:

1. **Given** two devices each connected an account of the same vendor, **When** they sync, **Then** both accounts are
   listed on both and none is deleted.
2. **Given** a device with an older version of HaexVault, **When** it receives a second account, **Then** it deletes
   neither account by receiving it. What it does when the person signs in, signs out or removes there is stated in
   the plan and covered by a test.

### Edge Cases

- **The same account is connected twice**: allowed; it uses the same quota. HaexVault does not compare accounts.
- **A vault that already holds two connections of one vendor**, one of them hidden until now: both are listed after the
  update, the second with a number.
- **The usage limit of an account is reached** while another account of the vendor has quota left: the chat shows the error
  and keeps its model; the user picks a model of the other account.
- **A signed-out account** keeps its row; "Sign in" on that row signs in this account and never creates another.
- **Two sign-ins of one vendor at the same time**: the second is refused until the first ends.
- **Phones**, where the programs do not run (094 FR-016): unchanged.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: A vault MUST be able to hold any number of accounts for each subscription vendor, each a provider with its
  own identity, name, switch, models, favorites, hidden models, grants and profile membership.
- **FR-002**: Signing in MUST state whether it is for a new account or for a given existing one. It MUST NOT choose an
  existing account by the vendor alone.
- **FR-003**: A sign-in that does not finish MUST leave every existing account unchanged and MUST NOT leave a new one.
- **FR-004**: A request, a model refresh and an extension's model job MUST use the credential of the account the model
  belongs to, and MUST NOT fall back to another account when it is missing, rejected or out of
  quota. The error MUST be shown, and the chosen model and account MUST stay as they are until the user changes them.
- **FR-005**: The credential of an account in the password manager (096) MUST be found by the account, not by the vendor.
  An entry stored before this feature MUST stay usable without a new sign-in.
- **FR-006**: Sign out and remove MUST affect one account only. Removing the program MUST be a separate action.
- **FR-007**: HaexVault MUST NOT merge or delete accounts because they have the same vendor.
- **FR-008**: The settings MUST list each account as a row with a view of its own. The program's state and actions MUST be
  shown there with a note that they apply to every account of the vendor.
- **FR-009**: "Add provider" MUST offer every vendor this device supports, connected or not (amends 121 FR-025).
- **FR-010**: Every place that names a provider MUST show the account's name; without one, the vendor's name, followed by
  a number from the second account on. The number MUST NOT change when another account is removed.
- **FR-011**: The actions for agents (connect, sign out, remove) MUST name the account and MUST keep their present
  protection (121 US6).

### Key Entities

- **Account**: a provider of a subscription vendor: identity, vendor, name, sign-in, switch.
- **Program**: the installed tool of a vendor on a device (094), used by all accounts of the vendor.

## Success Criteria _(mandatory)_

- **SC-001**: With two accounts of one vendor, 100 % of the requests in a test with alternating and parallel chats use the
  sign-in of the chosen account.
- **SC-002**: Signing out of or removing one account leaves the other usable without a new sign-in, for all three vendors.
- **SC-003**: An existing vault with one account per vendor behaves as before after the update, without a new sign-in.

## Out of scope

- Switching accounts automatically, sharing the load between accounts, and showing the usage left.
- Several versions of one program for different accounts.
- New vendors.
