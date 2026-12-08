# Contract: Events

| Event                           | Payload | Sent by                                                                                | Rate                  |
| ------------------------------- | ------- | -------------------------------------------------------------------------------------- | --------------------- |
| `haex:message-history-appended` | none    | `message_history_record`, the diagnostic sink's append hook, `extensions::logs::write` | at most once a second |

The open page answers with `message_history_list` and `newerThan` set to its newest entry. The throttle is one shared
gate in `src-tauri/src/message_history/notify.rs`: the first append after a quiet second sends at once, later ones within
the second send one event at its end. The sink's hook must not log (as `on_unwritable`).

The recorder listens to the existing `haex:diagnostic-log-changed` event (spec 098 `contracts/events.md`) for the vault
session token; it sends nothing while the token is null.
