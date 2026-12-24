# Tauri commands: 122 stage 1

| Command                             | Arguments                                    | Result                                     | Errors                                                                                  |
| ----------------------------------- | -------------------------------------------- | ------------------------------------------ | --------------------------------------------------------------------------------------- |
| `cli_tools_check_updates` (new)     | `vendor`, `force: bool`                      | `CliToolStatus`; emits `cli-tool-changed`  | `cli_tools.offline`, `server_error`, `bad_answer` (new)                                 |
| `cli_tools_install` (changed)       | `vendor`, `version?`, `acceptUntested: bool` | as today                                   | adds `untested_not_accepted`, `below_minimum`, `blocked`, `signature_invalid` (all new) |
| `cli_tools_status`                  | unchanged                                    | fields of data-model.md                    |                                                                                         |
| `cli_delegate_unverified_approvals` | unchanged                                    | vendors held back under the active profile |                                                                                         |

- `force: false` (view opened) reuses an answer younger than one hour; `true` is "Check for updates".
- Without `version`, `install` takes the newest tested version, as today.
- `acceptUntested` must be true for an untested version; the dialog is the only caller that sets it.
- A check for a vendor without `updates` returns the status unchanged and makes no request.
- A version answer is accepted only if it is a plain semver release (no pre-release, at most 32 characters).
