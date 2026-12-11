# Contract: Tauri commands

All commands need an unlocked vault (`active_database`); all are `#[tauri::command]` in
`src-tauri/src/message_history/commands.rs`. Types that cross to the interface are exported with `ts-rs` and carry the
`MessageHistory` prefix.

| Command                   | Arguments                                 | Result                  | Notes                                                                                                                                                 |
| ------------------------- | ----------------------------------------- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `message_history_session` | none                                      | `string \| null`        | the token of the open vault's message history session (research R3); `null` while no vault is open                                                    |
| `message_history_record`  | `sessionId`, `toast: MessageHistoryToast` | `()`                    | upsert by `toast.id`; dropped silently when `sessionId` is not the current message history session (research R3); prunes (data-model); emits R7       |
| `message_history_list`    | `query: MessageHistoryQuery`              | `MessageHistoryPage`    | merges toasts, log lines and extension entries of this device, filtered, newest first                                                                 |
| `message_history_around`  | `at: number`, `source`, `key`             | `MessageHistoryEntry[]` | every source, `at − 10 s … at + 10 s`, at most 100, oldest first (research R8); the entry `source` and `key` name is kept even beyond the nearest 100 |
| `message_history_ticket`  | `entry: MessageHistoryEntryRef`           | `MessageHistoryTicket`  | the draft of research R10/R11, every text scrubbed (R9); opens nothing                                                                                |
| `message_history_reach`   | none                                      | `MessageHistoryReach`   | the oldest time each source still holds (FR-008: "how far back")                                                                                      |

```text
MessageHistoryToast {
  id: string,                    // random, from the recorder (research R2)
  kind: "error" | "warning" | "success" | "info",
  title: string,
  description: string | null,
  origin: string,
  firstAt: number, lastAt: number, // Unix ms
  repeats: number,               // ≥ 1
}

MessageHistoryQuery {
  kinds: ("error" | "warning" | "success" | "info")[],   // empty = all
  sources: ("toast" | "log" | "extension")[],             // empty = all
  text: string | null,                                    // contains, case ignored, over title, text and origin
  newerThan: MessageHistoryCursor | null,                 // for R7: entries after this cursor, nearest first
  olderThan: MessageHistoryCursor | null,                 // for "Ältere laden"
  limit: number,                                          // clamped to 1…200
}

MessageHistoryCursor { at: number, source: string, key: string }  // a position in the order of the list (data-model)

MessageHistoryEntry {
  source: "toast" | "log" | "extension",
  key: string,
  at: number, firstAt: number | null,
  kind: "error" | "warning" | "success" | "info",
  level: string | null,
  origin: string,
  title: string,
  text: string | null,
  repeats: number | null,
}

MessageHistoryPage {
  entries: MessageHistoryEntry[],
  more: boolean,                 // beyond the page: older entries (no cursor, or `olderThan`), newer entries (`newerThan`)
  logReadable: boolean,          // false when the 098 log could not be read (FR-014); toasts are still listed
}

MessageHistoryEntryRef { source: string, key: string, at: number }

MessageHistoryTicket {
  title: string,
  environment: string,
  body: string,                  // full draft, for "Kopieren" and the preview
  linkBody: string,              // the body the link carries; equals `body` unless shortened; shown in the preview
  link: string,                  // new-issue link (title + linkBody), possibly shortened
  shortened: boolean,
  securityLink: string,          // private vulnerability report (research R10)
}

MessageHistoryReach { toasts: number | null, log: number | null, extensions: number | null } // Unix ms of the oldest
```

**Order of a page.** Without `newerThan` the entries come newest first. With `newerThan` they are the `limit` entries
that follow the cursor, nearest first (oldest first), and `more` says that newer ones remain. A cursor is compared as the
tuple `(at, source, key)`; an empty `source` and `key` sort before every entry of that time. The page therefore drains a
burst: it asks again with the last returned entry as the cursor until `more` is false, and only then shows the new entries
at the top. When more than 1 000 entries came in, it drops its list and loads the newest page again (the entries in
between stay reachable through "Ältere laden"). Every refresh asks from a cursor 30 seconds before its newest entry's
time and merges the answer by `(source, key)`, so an entry that was written late or changed is not missed (research R7).
Toasts older than 30 days are not returned, whether pruned yet or not (data-model).

Errors use the repository's `HaexError`. A log that cannot be read is not an error of `message_history_list`: the page
comes back with `logReadable: false` and the interface shows the error toast (FR-014). A failing `message_history_record`
is dropped by the recorder and never shown as a toast (it would record itself).

## Changed commands

| Command               | Change                                                                                            |
| --------------------- | ------------------------------------------------------------------------------------------------- |
| `extension_logs_read` | unchanged arguments; `LogEntry` gains `extensionId`. The across-extensions read is internal (R6). |

"Verlauf leeren" uses spec 112's deletion command for the kinds `message-history` and `diagnostic-log`; no command of
its own (research R12).
