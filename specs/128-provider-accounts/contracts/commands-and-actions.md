# Contracts: Several accounts per provider

## Tauri commands

| Command                       | Today                      | New                                                                                              |
| ----------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------ |
| `connect_cli_delegate`        | `vendor, name, email?`     | `vendor, name, email?, providerId?`; without `providerId` a new account. `name` counts only then |
| `submit_cli_delegate_code`    | `code, name`               | `code`                                                                                           |
| `cancel_cli_delegate_connect` | `vendor`; ends Abacus only | `vendor`; ends the open sign-in of any vendor. Idempotent                                        |
| `sign_out_cli_delegate`       | `vendor`                   | `providerId`                                                                                     |
| `delete_provider`             | `id`                       | unchanged; for an account it is refused while a request or sign-in of that account runs          |
| `cli_tools_remove`            | `vendor`                   | unchanged; removes no account                                                                    |

`cancel_cli_delegate_connect` names no session: it is sent by the dialog that started the sign-in, and a second sign-in of the
vendor is refused while one is open, so there is no other one it could mean.

`connect_cli_delegate` refuses a `providerId` that does not exist or belongs to another vendor, before the sign-in starts.

The event `delegate-connect-progress` gains `providerId`: the target, or on `success` the account that was written. It stays
absent while a new account has no row.

New error code: `delegate.signin_running: <vendor>`.

## Settings actions

| Action                              | Input                                  | Protection                       |
| ----------------------------------- | -------------------------------------- | -------------------------------- |
| `settings.delegate.connectProvider` | `vendor, name, email?, providerId?`    | guardrails, user only (as today) |
| `settings.delegate.submitCode`      | `code`                                 | guardrails, user only (as today) |
| `settings.provider.signOut`         | `providerId`                           | guardrails, user only (as today) |
| `settings.delegate.remove`          | `providerId`; removes the account only | guardrails, user only (as today) |
| `settings.delegate.removeProgram`   | `vendor`; removes the program only     | new: guardrails, user only       |

## Settings view

- **List**: one row per account with the vendor's icon and the account's name, ordered by vendor and then by creation; one row
  for each vendor of this device without an account; then servers and local models as today.
- **"Add provider"**: every vendor this device lists, then the server.
- **View of an account**: status, name, models. Actions: sign in or out, remove the account. The program's version, update and
  "Remove program" follow with the note that they apply to every account of the vendor.
- **Remove the account**: the question says that the sign-in and models go and the program stays.
- **Remove the program**: the question names every account of the vendor that cannot be used on this device without it.
- **Search**: one hit per account; vendor words find all accounts of the vendor.
