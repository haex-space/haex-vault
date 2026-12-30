# Research: background runs and agent tools for extension backends

Code read at `origin/main` `d86c4c207`.

## R1. The manifest needs a change in vault-sdk first

**Decision.** `backend.background: true` and, per tool, `backend: true`. Both are added to `haex-bundle` and the TypeScript
manifest types in vault-sdk, then haex-vault pins the new revision.

**Why.** `haex-bundle` refuses unknown keys in the `backend` block (`backend.rs`, `BLOCK_KEYS`) and in a tool (`tools.rs`,
`TOOL_KEYS`), at signing and at install. A tool with `backend: true` in a manifest without a `backend` block is refused there
too (FR-001).

**Alternative.** Treat every tool of an extension with a backend as served by it: no SDK change, but an extension could not
keep one tool in its frame, and the existing extensions that have both would change behaviour.

## R2. A run without a frame is the frame's call with a session nobody can reach

**Decision.** A new `FrameSession` marked unattended, not inserted into the `FrameRegistry`, ended when the run ends. It goes
through `backend::run_call`: gate, component load, bounds of spec 129, `SessionBridge`.

**Why.** The gate already cancels on vault lock, disable, update and removal (110 FR-027, FR-033), and the host runner already
bounds every host call. No frame id can reach the session, so no extension code can use it.

**Alternative.** A second execution path without a session: every host method would need a second caller type.

## R3. Unattended runs never ask

**Decision.** In `bridge::dispatch::call`, an unattended session turns `PermissionPromptRequired` into `PermissionDenied` and
raises no question. `call_as_backend` also refuses, for an unattended session, every method outside a fixed list
([contracts/unattended-methods.md](contracts/unattended-methods.md)).

An unattended session also ignores the temporary decisions of the vault session (allowed without "remember"): they
answered one frame's question, not a run nobody watches. Temporary denials still count.

Unattended runs end their session with `session.end()` and nothing else: the extension-wide teardown would end things of
open frames.

**Why.** Questions are raised in that one place. Dialogs (file pickers, confirm) and things that outlive a call (shells,
watches, lobbies, mail watches, model jobs, streams) are not behind it, so a list that refuses by default is needed: a new
bridge method is then not available to unattended runs until someone adds it.

**Consequence.** A backend tool that needs a permission the user has not granted fails with a refusal the agent sees. For
backend tools this replaces 018 FR-014 (a question that names the agent as its cause). For unattended runs it also narrows
110 FR-012 (a backend request for an undeclared permission asks the user): it is refused.

## R4. Scheduling

**Decision.** One task per vault session, started after the vault is opened and ended by the gate's close token. Once a
minute it takes the extensions that are switched on, whose effective bundle declares `background`, and that are due (never run in this session, or 15 minutes since the last start)
and runs them one after another. It does not take a slot of the backend scheduler.

**Why.** One run at a time on the device gives FR-007 and FR-008 without new bounds, and a device that slept finds each
extension due once. Memory in the worst case grows by one call's ceiling (an eighth of the device) above spec 129's half.

**Consequence.** A long run delays the background runs of other extensions.

## R5. State is local to the device

**Decision.** `extension_background_devices` (the switch, synced, one row per device as ADR 0001 asks) and `extension_background_runs_no_sync` (the last 20 runs per
extension). Confirmation is the installed manifest itself; install and update compare it with the previous bundle.

**Why.** FR-009 needs a switch per device that only that device reads. A development version has no row in `extensions`, so
neither table has a foreign key to it; removal deletes the rows.

**Alternative.** A `_no_sync` table for the switch: it travels with a copied vault file and would run the backend on a
device where nobody switched it on.

## R6. Tool runs

**Decision.** `ExtensionTool` runs a backend tool through `run_call` with `{"kind":"tool","name":…,"payload":…}` and goes
through the scheduler like a frame call. Its time bound is the smaller of the effective run time and 018's `CALL_TIMEOUT`;
stopping the turn cancels it. The result is capped as today (`MAX_RESULT_BYTES`).

**Why.** The user waits for a tool, so it queues with frame calls. The `world` stays `haex:backend@0.1.0`: a component already
answers an unknown `kind` with an error.
