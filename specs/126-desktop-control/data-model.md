# Data model: Desktop control for agents

**Plan**: [plan.md](plan.md) | **Spec**: [spec.md](spec.md)

Nothing here needs a migration: rights are rows of the existing table of rights, the rest is a device preference or lives in
memory.

## Stored

### Rights of a profile (`src-tauri/src/mcp_server/grant_rows.rs`)

| Group     | Key   | Level                                           | No row means                        |
| --------- | ----- | ----------------------------------------------- | ----------------------------------- |
| `desktop` | empty | `look`, `operate`                               | nothing (FR-003)                    |
| `voice`   | empty | `every_question`, `every_question_and_settings` | approvals of its own steps (FR-033) |

In `Rights`: `desktop: DesktopLevel { Off, Look, Operate }` and `voice: VoiceDecisions { OwnSteps, EveryQuestion,
EveryQuestionAndSettings }`, both left out when they have the default. An older version ignores the rows.

### Device preferences (never synced)

| Key                    | Value           | Meaning                                                              |
| ---------------------- | --------------- | -------------------------------------------------------------------- |
| `desktop.holdAccess`   | `true`, `false` | Keep the system's access to the screen while the vault is open (R15) |
| `desktop.restoreToken` | text            | The system's token, where it gives one; never shown, never logged    |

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

- A pause by a question ends with the answer. A pause by the user's own movement ends only when the user says so.
- An ended session does not start again; the next one asks.

### Gate state (Rust, one per process)

`open` when no session runs or the session is paused and 500 ms have passed since the agent's last input; else `closed`
with the rights of the session's profile.

### Open consent question

| Field    | Meaning                                                                                     |
| -------- | ------------------------------------------------------------------------------------------- |
| `id`     | of the asking module                                                                        |
| `kind`   | one per kind of question                                                                    |
| `facts`  | who asks, what for, how long it holds; words of an agent or extension marked as their claim |
| `effect` | reversible or for good                                                                      |
| `decide` | takes yes or no; the first answer counts                                                    |

### In the library

| Type        | Fields                                                                                        |
| ----------- | --------------------------------------------------------------------------------------------- |
| `Abilities` | picture, elements, element positions, pointer, keyboard, open program, pointer reports        |
| `Picture`   | id, size, pixels, scale to the source; the last three are remembered for R12                  |
| `Element`   | number, role, name, value (never of a password field), actions, position if true              |
| `Step`      | move, click, drag, scroll, type, keys, press element, set text of element, open program, wait |
| `Report`    | steps done, the one that failed with its reason, whether the screen changed                   |
