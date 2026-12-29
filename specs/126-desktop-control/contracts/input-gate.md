# Contract: the gate for the window's commands

`src-tauri/src/desktop/gate.rs`, used by `VaultGate::wrap`. Research R13.

## Decision

```text
gate open (no session, or paused; see below)   → the command runs
command in ALWAYS                              → runs
the session belongs to another vault's process → refused: agent_has_input
command in BY_RIGHT and the profile covers the
  whole area                                   → runs
otherwise                                      → refused: agent_has_input
```

- `ALWAYS`: what the window sends by itself (watching, loading lists of open areas, saving the window layout, status), stop and
  pause of the desktop session, and `close_instance`.
- `BY_RIGHT`: commands of an area with a right, named with the scope of the action catalog (`chat.write`, `contacts.read`, …)
  and whether the command reads or writes. `covers_whole_area` (`src-tauri/src/mcp_server/grants/coverage.rs`) decides, and
  the right must hold without limits: a window command runs as the user and reaches everything in its area. A profile that
  may read only the entries of one tag or one group of contacts therefore gets that area refused and covered, and uses the
  tools, which check each entry.
  - **Files** never open: a profile names each storage and folder, none of its rights means all of them.
  - **Passwords** open with "read" for everything there is to see, showing and copying a password included, and with "read and
    change" for changes, each only without a limit to tags (operator, 2026-12-27). With such a limit the agent uses the tools.
- `set_pref`: `ALWAYS` for keys the window writes by itself, `BY_RIGHT` for keys with a scope, else refused.
- `extension_bridge_call` is in `ALWAYS`: extensions work in the background and must not break. Their own permissions hold as ever,
  a new permission is a consent question, and the area of an extension the profile lacks is covered.
- Never on either part: every command that answers a consent question, every change of a protected setting, unlocking
  and the passphrase.

## When it opens

The gate opens when all of these hold:

1. There is no session, or it is paused, by the user or by an open question.
2. 500 ms have passed since the system took the agent's last input. `device_state()` of the library gives that time after a
   pause and after an end; `DeviceHold::held_for()` gives it while this process holds the device for a question.
3. The window has answered a round trip that began after that. Input already in the window's queue is handled before the answer,
   also when the window is busy and takes it late. Input that is still on its way through the system is covered by the
   500 ms only; T016 measures that way.

It closes at once.

## Effect

- The refusal reaches the window as `HaexError::AgentHasInput`. It shows a toast: "Das kannst nur du entscheiden. Der Agent hat
  gerade die Maus." with the action to take over, which pauses the session. The log gets command and agent (FR-016b).
- An area without its right shows "Der Agent darf das nicht sehen" instead of its content while the gate is closed (FR-017).
  Content already on the screen is covered the moment the gate closes. The content leaves the page and is not only
  painted over, so that the element list does not hold it either. The agent gets a picture or an element list only after
  the window has confirmed the cover, at the start and after every pause.
- Each process watches the state of the session, so a second vault covers its areas when the session starts, not only at
  its next command.

## Checks that fail the build

1. Every name on the lists exists in `src-tauri/src/command_list.rs` or `invoke_handler.rs`.
2. No name of a consent register entry (`src-tauri/src/consent/`) and no command of an action with the scope `guardrails` is on a
   list.
3. `src/` calls no `plugin:` command that is not on the list of the test.
4. For every command not listed: with the gate closed the body does not run (one table-driven test over all names).
