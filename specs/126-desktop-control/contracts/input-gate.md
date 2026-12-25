# Contract: the gate for the window's commands

`src-tauri/src/desktop/gate.rs`, used by `VaultGate::wrap`. Research R13.

## Decision

```text
gate open                                      → the command runs
command in ALWAYS                              → runs
the session belongs to another vault's process → refused: agent_has_input
command in BY_RIGHT and the profile covers it  → runs
otherwise                                      → refused: agent_has_input
```

- `ALWAYS`: what the window sends by itself (watching, loading lists of open areas, saving the window layout, status), stop and
  pause of the desktop session, and `close_instance`.
- `BY_RIGHT`: commands of an area with a right, named with the scope of the action catalog (`files.write`, `chat.write`,
  `passwords.read`, …). The same function decides as for tool calls (`covers_scope`).
- `set_pref`: `ALWAYS` for keys the window writes by itself, `BY_RIGHT` for keys with a scope, else refused.
- `extension_bridge_call` is in `ALWAYS`: extensions work in the background and must not break. Their own permissions hold as ever,
  a new permission is a consent question, and the area of an extension the profile lacks is covered.
- Never on either part: every command that answers a consent question, every change of a protected setting, unlocking,
  passphrase, revealing or copying a secret.

## Effect

- The refusal reaches the window as `HaexError::AgentHasInput`. It shows a toast: "Das kannst nur du entscheiden. Der Agent hat
  gerade die Maus." with the action to take over, which pauses the session. The log gets command and agent (FR-016b).
- An area without its right shows "Der Agent darf das nicht sehen" instead of its content while the gate is closed (FR-017).
  Content already on the screen is covered the moment the gate closes.

## Checks that fail the build

1. Every name on the lists exists in `src-tauri/src/command_list.rs` or `invoke_handler.rs`.
2. No name of a consent register entry (`src-tauri/src/consent/`) and no command of an action with the scope `guardrails` is on a
   list.
3. `src/` calls no `plugin:` command that is not on the list of the test.
4. For every command not listed: with the gate closed the body does not run (one table-driven test over all names).
