# Data model: Desktop control for agents

**Plan**: [plan.md](plan.md) | **Spec**: [spec.md](spec.md)

Rights are rows of the existing table of rights. Only the system's token needs a table of its own. The rest lives in memory.

## Stored

### Rights of a profile (`src-tauri/src/mcp_server/grant_rows.rs`)

| Group     | Key           | Level                                           | No row means                                            |
| --------- | ------------- | ----------------------------------------------- | ------------------------------------------------------- |
| `desktop` | empty         | `look`, `operate`                               | nothing (FR-003)                                        |
| `desktop` | `hold_access` | `allow`                                         | the system is asked again before each session (FR-015a) |
| `voice`   | empty         | `every_question`, `every_question_and_settings` | approvals of its own steps (FR-033)                     |

In `Rights`: `desktop: DesktopLevel { Off, Look, Operate }`, `desktop_hold_access: bool` and `voice: VoiceDecisions { OwnSteps,
EveryQuestion, EveryQuestionAndSettings }`, each left out when it has the default. An older version ignores the rows.

### Access to the screen

| Where                                        | Value | Meaning                                                           |
| -------------------------------------------- | ----- | ----------------------------------------------------------------- |
| Table `haex_desktop_access_no_sync`, one row | text  | The system's token, where it gives one; never shown, never logged |

The rights of a profile reach the other devices. The token opens the screen of this device, so it stays here (ADR 0001) and
is listed in `src-tauri/src/local_data/registry.rs`.

### Log

A desktop session writes to the agent log that exists: start (agent, model, where the pictures go), each series of steps
with purpose and result, refused attempts (FR-016b), end with reason. Answers by voice (FR-036): question, answer, time.
Never a picture, never the typed text: a typed step is logged by its length.

## In memory

### Desktop session (HaexVault)

| Field      | Meaning                                                                 |
| ---------- | ----------------------------------------------------------------------- |
| `agent`    | who has the screen, from the caller, never from the input               |
| `profile`  | whose rights hold; read again before every call                         |
| `approved` | in Manuell: purpose, turn and program that the user agreed to (FR-004a) |
| `state`    | see below                                                               |

```text
        user agrees                     question open, own movement, pause
 none ─────────────▶ running ◀─────────────────────────────────────────────▶ paused
                        │        question answered / user says "weiter"         │
                        └───────────────▶ ended ◀───────────────────────────────┘
        stop · vault closes · screen locks · right taken away · system ends the sharing
```

- The session has two reasons to pause, kept apart, and it runs only when neither holds. **Questions**: each open question holds
  the device (`DeviceHold`), also one of another vault's process, and it lets go when it is answered. **The user**: own movement
  or the pause button, which ends only when the user says so.
- While paused for either reason the agent can neither operate nor look.
- An ended session does not start again; the next one asks.

### Gate state (Rust, one per process)

`open` or `closed` with the rights of the session's profile. `contracts/input-gate.md` says when it opens, after an end as
after a pause.

### Open consent question

| Field     | Meaning                                                                                     |
| --------- | ------------------------------------------------------------------------------------------- |
| `id`      | of the asking module                                                                        |
| `kind`    | one per kind of question                                                                    |
| `facts`   | who asks, what for, how long it holds; words of an agent or extension marked as their claim |
| `effect`  | reversible or for good                                                                      |
| `decide`  | takes yes or no; the first answer counts                                                    |
| `missing` | what a yes needs beside it: a choice, a tag, the vault password                             |

### In the library

| Type        | Fields                                                                                        |
| ----------- | --------------------------------------------------------------------------------------------- |
| `Abilities` | picture, elements, element positions, pointer, keyboard, open program, pointer reports        |
| `Picture`   | id, size, pixels, scale to the source; only the last one is remembered for R12                |
| `Element`   | number, role, name, value (never of a password field), actions, position if true              |
| `Step`      | move, click, drag, scroll, type, keys, press element, set text of element, open program, wait |
| `Report`    | steps done, the one that failed with its reason, whether the screen changed                   |
