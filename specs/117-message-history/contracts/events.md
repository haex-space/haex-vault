# Contract: Events

| Event                           | Payload          | Sent by                                                                                | Rate                  |
| ------------------------------- | ---------------- | -------------------------------------------------------------------------------------- | --------------------- |
| `haex:message-history-appended` | none             | `message_history_record`, the diagnostic sink's append hook, `extensions::logs::write` | at most once a second |
| `haex:message-history-session`  | `string \| null` | the unlock (the new token) and the close of a vault (`null`)                           | once per change       |

The open page answers with `message_history_list`, `newerThan` set to a cursor 30 seconds before its newest entry, and
drains the answer as the page rule of `commands.md` says; it merges by `(source, key)`. The time of an entry is not a
watermark that can be trusted alone: a toast carries the time of the interface, a log line the time it was formatted, and
an extension entry the time it was taken (the insert follows it, so a late insert can come after a newer entry), so the
overlap and the merge catch what arrives late. An entry that is later than 30 seconds appears at the next full load.
The throttle is one shared gate in `src-tauri/src/message_history/notify.rs`: the first append after a quiet second sends at once, later ones within
the second send one event at its end. The sink's hook must not log (as `on_unwritable`).

The recorder takes the vault session token from `message_history_session` and the event `haex:message-history-session`;
it sends nothing while the token is null. The token belongs to the open vault, not to the diagnostic log: it exists when
the log could not be attached too, so a toast about an unreadable log is kept (FR-002, FR-014).
