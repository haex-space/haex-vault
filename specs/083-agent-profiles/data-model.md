# Data Model: Agent profiles

**Feature**: [spec.md](./spec.md) | **Research**: [research.md](./research.md)

## Tables (migration `0054_agent_profiles`, synced, vault wide)

No `vault_device_uuid`, no UNIQUE besides the primary key (a conflict halts the sync), no cascading foreign key
(deletes are explicit CRDT deletes in the same write, so each leaves its marker; `passwords/trash.rs` is the
precedent). `HAEX_TRIGGER_VERSION` 34 to 35, with a line in its history comment.

| Table                        | Column        | Type                     | Meaning                                                                                       |
| ---------------------------- | ------------- | ------------------------ | --------------------------------------------------------------------------------------------- |
| `haex_agent_profiles`        | `id`          | TEXT PK                  | UUID; `STANDARD_PROFILE_ID` for "Standard"                                                    |
|                              | `name`        | TEXT NOT NULL            | shown name; for "Standard" the label is translated, the stored name is ignored                |
| `haex_agent_profile_grants`  | `id`          | TEXT PK                  | UUIDv5 of `{profile}:{group}:{key}`                                                           |
|                              | `profile_id`  | TEXT NOT NULL            | the profile                                                                                   |
|                              | `grant_group` | TEXT NOT NULL            | `operate`, `browser`, `passwords`, `extension`, `commands`                                    |
|                              | `grant_key`   | TEXT NOT NULL DEFAULT '' | as in `haex_mcp_agent_grants`                                                                 |
|                              | `level`       | TEXT NOT NULL            | as in `haex_mcp_agent_grants`                                                                 |
|                              | `scope_tags`  | TEXT                     | as in `haex_mcp_agent_grants`                                                                 |
| `haex_agent_profile_members` | `id`          | TEXT PK                  | UUIDv5 of the subject alone (`member_id(subject)`); again so since 2026-12-12, FR-006         |
|                              | `subject`     | TEXT NOT NULL            | `agent:<haex_mcp_agents.id>` or `provider:<provider id>` (revised 2026-12-12: no `model:`)    |
|                              | `profile_id`  | TEXT NOT NULL            | the profile the subject is a member of; `STANDARD_PROFILE_ID` is allowed and means "Standard" |

**There is no active profile** (revised 2026-12-12, FR-006a). The vault preference `agent_profile.active` is no longer written
or read; the maintenance step "Migration to one profile each" deletes it. A model has no member row: its rights are those of
its provider.

The columns of `haex_agent_profile_grants` after `profile_id` and their group, key and level semantics are those of
`mcp_server/grant_rows.rs` (header comment); the code that turns rows into `Rights` and back is shared, not copied.

The `passwords` row is keyed by the tag new entries get, so two devices can leave two rows. What they have in common
applies, the same on every device: the lower level and the tags both reach (no tag in common, or a row that cannot be
read: no password right). Saving the profile again leaves one row.
Browser rows include the block list of spec 065 FR-047 (`blocked`), the level for all websites (`*`) and the request
rules (`request:<site>`).

## Rules

- **Standard**: `STANDARD_PROFILE_ID` is a fixed UUID. While `haex_agent_profiles` has no row with it, its rights are
  `grants::default_rights()`. The first edit inserts the profile row and the grant rows. It cannot be deleted or
  renamed.
- **Name**: free text, not unique (decided, research R13 Q4; FR-002): two profiles may have the same name. Only `name_empty`
  is refused. The profile id is the identity; the resolver and every row refer to ids, never to names.
- **One profile per external agent and per provider, last write wins** (revised 2026-12-12, FR-006): a subject `agent:<id>` or
  `provider:<id>` has one member row at most, and its id is derived from the subject alone (`member_id(subject)`, the
  function that was `legacy_member_id`), so the primary key is the uniqueness. There is no UNIQUE constraint (a conflict of
  one halts the sync, see the head of this file). Setting a profile is an upsert of that row: insert when absent, else
  update `profile_id`; when two devices do it at once they write the same row and the sync decides per column by the HLC,
  the later write wins, like for every synced value. "Standard" is a write of the same row with `STANDARD_PROFILE_ID`, never a
  delete (so a change is always one kind of write, and no tombstone that expires takes part); a subject with no row is in
  "Standard" too. A subject with two rows, which only an old version leaves, reads as "Standard", and the next write deletes
  every row of the subject but its own. Abo-Agents (`delegates.rs`) are not external agents here: their rights come from the
  model of the chat, so from its provider.
- **A model has no member row** (revised 2026-12-12, FR-006): its profile is that of its provider (Resolution). A model whose
  provider row is not here has "Standard".
- **The chat offers every model** (revised 2026-12-12, FR-006b): `resolve::model_available`, `AgentSubjectView.available`,
  `inStandard` and the refusal `chat.error.modelNotInProfile` in `chat::send::start_turn` are removed.
- **Member count**: count subjects by their resolved profile, counting external agents, and models through their provider
  (a provider itself is not counted). For "Standard", this includes subjects with no member row, a single row naming
  "Standard" or a deleted profile, or multiple rows (which resolve to "Standard"), every agent that registers later, and
  every model of a provider in the same state.
- **Dangling profile**: a member row whose `profile_id` has no profile row counts as "Standard". So a profile deleted on one
  device while another moves a subject into it ends in "Standard" for that subject, with no rule of its own.
- **Which writes delete** (revised 2026-12-12): the user's choice of a profile for a subject, "Standard" included, is an upsert
  of its row. Deleting a profile, revoking an agent and the maintenance step delete rows; nothing else does.
- **Unreadable rows**: a grant row with an unknown group, level or key is skipped (less, never more). A membership row that
  cannot be read is also fail-closed and grants no rights; this is distinct from a readable row naming a deleted profile,
  which resolves to "Standard". Multiple readable membership rows resolve to "Standard" (FR-006). PR A makes the
  shared converter strict where it is not today: `commands` only with the empty key, `operate` only with a key of
  `OPERATE_SCOPES` (research R9).
- **Delete a profile**: in one write, delete its grant rows, delete its member rows (the subjects are in "Standard"
  afterwards), delete the profile row. The command returns the number of subjects moved, and the page asks first (FR-009).
- **Delete an agent** (`manage::revoke`): also delete all of `agent:<id>`'s member rows.
- **Provider that is gone**: its `provider:` member row stays until the user removes it (FR-008).
- **Which models are listed** (`agent_profiles::subjects`): every model row of the local chat provider, whatever the state
  of its file on this device (the row exists once a file was downloaded or imported on any device); a model row whose
  provider row is not here yet counts as local when it has a file hash; the chat models of API providers; every model of a
  provider with a member row. `AgentSubjectView.local` marks the first group, so the page lists those as rows and the API models in a pick list.

## Subject

```text
Subject = Agent(agent_id)        -- external agent or Abo-Agent, a row of haex_mcp_agents on this device
        | Provider(provider_id)  -- the local provider, an API provider, an Abo-Agent's provider; the only member kind besides Agent
        | Model(model_id)        -- a model of the local agent (catalog id, or provider id : remote id); never a member, follows its provider
kind label (UI) = "Externer Agent" | "Abo-Agent" | "Lokaler Agent"
```

The label of an `Agent` follows `haex_mcp_agents.kind` (`external` is an Externer Agent, `claude_code_delegate` and
`codex_delegate` are Abo-Agents); a `Model` is always a local agent (UI label: "Lokaler Agent").

## Resolution

```text
rights_of(subject):
  owner = subject                                    -- an external agent (or a provider)
        | the provider of the model's row in `models` -- a model, an Abo-Agent's model too
        | none                                        -- a model whose provider row is not here
  rows = owner's member rows                         -- none when owner is none
  if any membership row is unreadable: return no_rights()
  profile = rows[0].profile_id if rows.len() == 1 and that profile exists, else STANDARD   -- readable multiple rows or dangling profile: STANDARD
  if profile == STANDARD and it has no profile row: return default_rights()
  return grant_rows::rights_of(rows of profile)      -- unknown rows skipped
```

Called by: the MCP connection admission and refresh (`connection.rs`, `attach.rs`, `delegates.rs`, `oauth_flow.rs`,
`live.rs`), `password_env.rs`, `agent_browser/env.rs` (`rights`, `password_rights`), the local agent's offer of each
step and dispatch of each call (`chat/tools/offer.rs`, `chat/turn/`). For the local agent the subject is the model of the turn, read from the task-local `AgentTask`
(`chat/tools/agent_task.rs`), resolved to its provider's profile; a call outside a turn resolves as "Standard" (research R6).

## State changes

| Change                                 | Writes                                                                                                                                      | Then                                    |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| create profile                         | profile row                                                                                                                                 | feed (below)                            |
| rename                                 | profile row                                                                                                                                 | feed                                    |
| set rights of a profile                | delete and insert its grant rows (and the profile row for "Standard" the first time)                                                        | feed; an agent change event for pages   |
| add a subject to P / remove it         | upsert of the subject's row (`member_id(subject)`) with P, after deleting its other rows; remove is an upsert with "Standard", not a delete | feed; an agent change event for pages   |
| delete a profile                       | see Rules: a delete of the member rows that name it (a revoke of an agent deletes its row too)                                              | feed; an agent change event for pages   |
| remember (website, fill, request rule) | rows of the profile of the subject (browser group)                                                                                          | feed                                    |
| agent registers                        | the member row of the profile the user chose (none for "Standard", the default)                                                             | feed                                    |
| any of the three tables by sync        | the rows another device wrote                                                                                                               | feed; the pages reload from their event |

Adding an external agent or a provider to P also deletes its other member rows in the same write (see "One profile per external agent and per provider" above). Only `agent:` and `provider:` subjects can be added; `subject_unknown` for a `model:` subject.

**Feed**: every commit that touches `haex_agent_profiles`, `haex_agent_profile_grants` or
`haex_agent_profile_members` reaches `core.vault_changes`, whether it was written here or arrived by sync. The MCP
server re-resolves the rights of every live session from it (research R5). No writer calls a refresh of its own. The key
`agent_profile.active` is no longer in the feed filter of the MCP server (revised 2026-12-12).

## The group `delegate` (PR J3)

`grant_group` `delegate` (spec FR-030): a row `autonomy` at `standard`, `ungated` or `gated_permissive`, and a row
`deny:<category>` at `on` for each deny category (`workspace_escape`, `network_access`, `credential_paths`). Without a readable
`autonomy` row, or with a `deny:` row whose category this build does not know, the group is absent (reading skips less than the
user set, so an older build asks for every call instead). Absent means `standard`: every call asks. "Standard" without a row
of its own has the factory group `ungated` with no deny rules. `Rights.delegate: Option<DelegateRights { autonomy, deny }>`,
read by `agent_profiles::resolve::delegate_rights(model)`; the chat puts it into `ChatRequest.autonomy_mode` and
`autonomy_deny`, and the adapter's `DelegateChatContext.deny_rules` carries the deny rules to the approval bridge. The
maintenance step `agent_profiles::delegates::convert_autonomy_settings` moves the preferences `chat.autonomy_mode` and
`cli_delegate.deny_rules` into "Standard" once and deletes them.

## The group `contacts` (PR K1)

`grant_group` `contacts` (spec FR-032): a row `*` for all contacts and a row `group:<contact group id>` per group, at `read`,
`readWrite` or `denied`. A level this build does not know reads as `denied` (skipping the row would give more than the user
set); a key that is neither `*` nor a group is no right. `Rights.contacts: ContactsRights { all, groups }`; `rows()` gives
the `(target, status)` pairs the address book's checks (`contacts::agent::grants_from`, `asks`) have always read. Without an
entry the agent is asked. Replaces the rows of kind `contacts` of `agent_file_permissions`, which are no longer read.

## The group `files` (PR K2)

`grant_group` `files` (spec FR-033): the rows `device`, `shares` and `sync` at `on`, a row `storage:<storage id>` per storage and a
row `folder:<storage id>/<folder id>` per encrypted folder at `read`, `readWrite` or `denied` (a level this build does not know
reads as `denied`, a key it does not know is no right); a folder row for cloud models too carries the scope tags `["cloud"]`.
`Rights.files: FilesRights`, turned into the grants the file checks read by `FilesRights::grants()`; the device is granted or
refused there, for the chat's agent as for any other. Replaces `agent_file_permissions`, dropped by migration `0059`.
`Identity` (`agent_profiles/identity.rs`) reads the rights of a data action for the chat's agent (the model of the turn), a
registered agent and an Abo-Agent's model, and writes an answer into the profile it was asked in only. Removing a storage deletes
its `storage:` and `folder:` rows in every profile (`store::remove_storage_rights`).

## Provider memberships (PR M, revised 2026-12-12)

`haex_agent_profile_members.subject` may be `provider:<provider id>` (spec FR-034); no migration, the column is free text. A
row's id is `member_id(subject, profile)` as for any subject. `store::chain(subject)` is the subject and, for a model, the
provider of its row in `models`. Revised 2026-12-12: a model has no memberships, so `store::effective_memberships` of a model is
those of its provider alone (no union, no `left_standard`); two or more rows of the provider read as "Standard", not as unreadable.
`resolve::applying` no longer reads the active profile and checks the deterministic id of the provider's row only, so a row
that names another subject fails closed. A model that has no row in `models` is in "Standard". Deleting a provider's membership
puts the provider, and so every model of it, into "Standard".

## Migration `0057` (PR H; its reader rules are superseded 2026-12-12: rows are found by `subject`, see "Migration to one profile each")

`haex_agent_profile_members` keeps its table. Its rows from PR B and C are one per subject with an id derived from the
subject alone; after PR H a new row's id derives from subject and profile. The reader accepts both ids: the id of
subject and profile and the legacy id of the subject alone (`legacy_member_id`); a row with any other id makes the subject
unreadable, so it gets no right while a profile other than "Standard" is active. **Legacy rows are never rewritten.** An
earlier design rewrote them on open (a delete and an insert with the new id), but that insert is a new row: a device that
upgrades offline after another device removed the membership would write it again, the sync would take it for newer than the
removal, and the removal's tombstone expires after 90 days, so no check against it lasts. Without a rewrite there is no such
insert, and a removal deletes the row that holds the membership (matched by subject and profile, whatever its id), which every
device applies as an ordinary delete. Adding checks for the membership by subject and profile too, so a legacy row is never
doubled. The migration adds the non-unique index `haex_agent_profile_members_subject` (SQL cannot compute a UUIDv5) and
nothing else. The active profile starts as "Standard". `HAEX_TRIGGER_VERSION` rises to 37, so a device on an older version is refused by the
sync handshake, as for any schema change.

## Migration to one profile per external agent (revised 2026-12-10; superseded 2026-12-12 by the next section)

Opening a vault does not rewrite these rows. An external agent with more than one profile membership has no rights until
the user explicitly picks one profile; that write replaces the ambiguous memberships with the selected one (or removes
all rows for "Standard"). The resolver treats multiple rows as unreadable in the meantime, so opening the vault never
silently chooses a profile or grants rights. The existing `legacy_member_id` reader stays.

## Migration to one profile each (revised 2026-12-12)

An idempotent maintenance step on open, like the two below it, with no migration marker. The notice is separate device-local
UI state: it is recorded only on a device where this step itself changes rights, shown once, and its dismissal is persisted
locally so reopening the vault cannot record or show it again. A device that only receives the synced deletes does not record
the notice. In one write
(ordinary CRDT deletes, so every device converges), in this order, computing the rights of every model before and after:

0. Compute, with a function local to this step that keeps the old rule (the preference `agent_profile.active`, the member rows
   of the model, of its provider and of an agent, as the resolver read them until 2026-12-11), the rights of every external agent
   and every model; this copy lives as long as the step does and is not used anywhere else. After steps 1 and 2 compute them
   again with the new resolver; the difference is the notice of step 4.
1. Per `provider:` or `agent:` subject with more than one member row: delete **all** of them, so the subject is in "Standard"
   (decided 2026-12-12; the profile that applied to it before is not kept, so its rights can change).
2. Delete every `model:` member row. (Rows of a provider or agent that name "Standard", the "not in Standard" marker of
   FR-006b of 2026-11-07 included, stay and read as "Standard".)
3. Delete the preference `agent_profile.active`.
4. When this execution deletes membership rows and the rights of at least one external agent or model differ before and
   after steps 1 and 2, record a device-local notice with the number of agents and models changed. KI → Agentenprofile shows
   it once; dismissal is persisted in that device-local notice state. Nothing changed produces no notice. A device that only
   receives the synced deletes records no notice.

The step only deletes and never writes a membership, so a device that runs it late cannot bring back a membership another
device removed or changed (the reason the legacy rows were never rewritten, below). A subject with a single row keeps it,
whatever its id: the reader finds a subject's rows by the column `subject` (the index `haex_agent_profile_members_subject`),
not by id; the next write of that subject deletes the old row and writes the row with `member_id(subject)`. A device that has
not run the step yet reads several rows as "Standard" and a model through its provider only, never through its old rows.

`HAEX_TRIGGER_VERSION` rises by one with this change (decided 2026-12-12 as the default; check the current value when it is
done), although no table changes: a build that still knows an active profile writes the preference and the `{subject}:{profile}`
rows, so it is refused by the sync handshake instead of mixing with the new rules, which is what the edge case "a device on an
older version" of the spec relies on.

## The reset

There is no migration state. The old rows of `haex_mcp_agent_grants` are not read after PR B (dropped in PR E, research R8);
the local agent's two old preferences are deleted by an idempotent maintenance step in PR C (research R7). Nothing marks a
step as done, because nothing is converted.

## Bindings

`Rights`, `BrowserRights`, `PasswordRights`, `SiteLevel`, `OperateLevel` are unchanged. New exported types:
`AgentProfileView`, `AgentProfileDetail`, `AgentSubjectView`, and the arguments of the commands in
[contracts/commands-and-actions.md](./contracts/commands-and-actions.md).
