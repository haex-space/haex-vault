# Research: Message history

## R1 How every toast is seen

**Decision**: A client plugin calls `useVueSonner()` of `vue-sonner` inside its own effect scope and watches its
`activeToasts`. Every `toast(...)`, `toast.error(...)`, `toast.promise(...)` and every update of an existing id reaches it,
including the bare `toast(...)` calls (10 sites) and the toasts the extension host shows. No call site changes.

**Rationale**: `useVueSonner` is a public export that subscribes to the one `ToastState` of the library; the visible
`Toaster` uses the same state. About 440 `toast.*(...)` calls in 202 files import `toast` from `vue-sonner` directly; changing them, or aliasing
the module, would touch every one of them and need a rule to keep new ones in line.

**Alternatives considered**:

- A wrapper module and a lint rule against importing `vue-sonner`: about 440 changes, and an extension of the rule set.
- Patching the methods of the exported `toast` object: does not reach the bare `toast(...)` call, which is a function.
- Polling `toast.getHistory()`: misses updates between polls and costs work while nothing happens.

**Details**: `activeToasts` holds the toasts on screen: expiry and dismissal both remove a toast from it. The recorder
therefore writes a toast when it appears and at each update, keeps its own map from the library's id to its entry id,
and treats the removal of a toast that is still loading as its dismissal (below). A toast's title or description may be a function or a component (`titleT`). A string is kept; a function
is called once and kept when it returns a string; anything else is kept as `[component]`. The library's types map as:
`error` → error, `warning` → warning, `success` → success, `info`, `default`, `normal` and `message` → information.
`loading` is not kept until it ends: the entry is written when the toast with that id turns into another type, or when
it is dismissed while still loading (then as information).

## R2 One entry per toast, repeats collapsed

**Decision**: The recorder gives each toast id a random entry id at first sight and sends the same entry id again when
the toast changes (an upsert). A toast with the same kind, title and description as the last entry within 10 seconds
raises that entry's count and last time instead of adding an entry. Two windows of the same vault share the one toast
state of the page, so a toast with a fixed id is one entry.

**Rationale**: A progress toast that ends in an error is one event, and a loop that fails a hundred times must not push
every other entry out of the bound of 500.

**Alternatives considered**: keying the row on the library's id (a counter that restarts with every page load, so two
runs collide); collapsing on the backend (the recorder already has the last entry at hand).

## R3 Where kept toasts live

**Decision**: A table `haex_message_history_no_sync` in the vault (one migration), written only through an app command
that carries the message history's own session token of the unlocked vault, shaped like the one of
`diagnostic_log_ui_message` (098 FR-007). The backend creates the token at the unlock (`message_history::session`,
started with the session services) and clears it at the close, and tells the interface through `message_history_session`
and the event `haex:message-history-session`. It drops a write whose token is not the current one, so a toast queued while
a vault closes never lands in the next vault. The token does not come from the diagnostic log: the log's session id is
null when the log could not be attached (an unwritable folder), and the toasts, among them the one that reports the
unreadable log (FR-014), must still be kept.
Each row carries `vault_device_uuid`; the page lists only this device's rows, so a vault file copied to another device
shows nothing of the first device.

**Rationale**: The vault file is encrypted; a toast text can hold the name of an entry, a contact or a file, and spec 098
FR-009 forbids vault content in the plain log file. `_no_sync` keeps it on the device (operator decision). The token
exists exactly while a vault is unlocked, so the recorder keeps nothing before the unlock (clarification of 2026-12-08).

**Alternatives considered**: writing toasts as lines into the 098 log (vault content in a plain file); a store in the
interface only (lost at the next start, against "später in Ruhe"); reusing `extension_logs_no_sync` (owned per
extension, capped and purged with the extension).

**Bounds**: after every insert, rows older than 30 days and rows beyond the newest 500 of this device are deleted in the
same transaction. At the unlock the same pruning runs once, so a vault opened after a long pause is trimmed at once, and
a timer of the session runs it every hour, so an open vault without new toasts does not keep a row past its 30 days.
Listing leaves out rows older than 30 days in any case.

## R4 Origin of a toast

**Decision**: The recorder takes the origin from the window manager: the app (or extension) of the focused tab at the
moment the toast is shown. A toast raised by the extension host for an extension's notification (spec 043 FR-023) passes
the extension's name as its origin.

**Rationale**: The library does not know the caller. The focused app is what the person was looking at, which is how
they will search for it later.

**Alternatives considered**: a stack trace per toast (expensive, and the frames name source files, not apps).

## R5 Reading the diagnostic log

**Decision**: A parser in `diagnostic_log/lines.rs` turns the files, oldest first (`rotation::files_oldest_first`), into
records: a line that starts with `[date][time][LEVEL][origin] ` begins a record, every line that starts with four spaces
continues it (spec 098 `contracts/log-format.md`). The sink is flushed first (`SINK.flush_sync`). The local date and time
of a line are turned into Unix milliseconds with the time zone of the device at reading; a line that cannot be parsed
becomes a continuation of the record before it, or a record of its own with level information and origin `?` when it is
the first line of a file. A round-trip test runs every record `format_record` can write through the parser. The key of a record is a hash of its
raw text with a counter for equal records of the same millisecond (not the file name and offset, which change when the
log rotates), so a cursor stays valid across a rotation.

**Rationale**: The log stays as spec 098 defines it, and is read, not copied (FR-004). The largest log ("Ausführlich", 5 ×
4 MiB) parses in well under a second; one read per page request keeps the code simple (ponytail: no index).

**Measured (T042, SC-004)**: 500 toasts and a 5 × 4 MiB log (202,720 records), release build on a desktop, five runs per query:

| Query                     | Median | Slowest run |
| ------------------------- | ------ | ----------- |
| No filter                 | 204 ms | 213 ms      |
| Errors only               | 197 ms | 200 ms      |
| Text of the oldest record | 210 ms | 216 ms      |
| Text without a match      | 208 ms | 211 ms      |

A phone has not been measured yet; a phone up to about 4.6 times slower than this desktop stays under one second. To repeat:
`cargo test --release --lib -- --ignored --nocapture a_page_of_a_full_history`.

**Alternatives considered**: a second, structured log file (two formats to keep in step); an index of offsets (worth it
only if the parse becomes measurable).

**Ceiling**: a change of the device's time zone or a DST switch shifts log lines against toasts by the offset for the
hour around the switch. Acceptable for reading; the toasts carry exact Unix times.

## R6 One list from three sources

**Decision**: One app command `message_history_list` merges the kept toasts, the log lines and the extension log entries
(spec 017 US5, read with the extended `extensions::logs::read` across all extensions of this device) in the backend,
applies the filters (kinds, sources, text without regard to case), and returns a page of entries newest first with a
cursor (time and a tie-breaker). The interface never merges.

**Rationale**: Filters and the search apply to the whole history, not to the page already loaded; the backend holds all
three sources. Paging keeps SC-004 for the full bound.

**Kind mapping**: log levels `ERROR` → error, `WARN` → warning, `INFO` and `DEBUG` → information; extension levels the
same. Only toasts are success.

## R7 New entries while the page is open

**Decision**: One event `haex:message-history-appended`, at most once a second, fired by (a) the toast command after a
write, (b) a new hook of the diagnostic sink after an append, next to `on_unwritable`/`on_writable`, and (c)
`extensions::logs::write`. The page then asks for the entries after a cursor 30 seconds before its newest one, drains the answer page by page until
`more` is false, and merges it by `(source, key)`.

**Rationale**: No polling while nothing happens, and a flood of lines costs one event a second. The time of an entry is
not a safe watermark: a toast carries the time of the interface and reaches the backend later, a log line is timed when it
is formatted and written in the order of the writer, and an extension entry is timed before its insert. The overlap and the
merge pick up what arrives late; `extensions::logs::write` takes its time inside the insert, so extension entries are in
the order of their ids. A burst of more than 200 entries is read in several pages of the same refresh; above 1 000 the page
loads again from the newest.

## R8 Neighbours and the ticket window

**Decision**: An entry's neighbours are the entries of every source from 10 seconds before to 10 seconds after it, at
most 100. The ticket uses the same window.

**Rationale**: The cause of a toast is usually written within a second before it; ten seconds holds a slow step without
pulling in unrelated work. One window for both keeps the preview equal to what the person already saw.

## R9 Removing personal details (shared with spec 111 FR-021)

**Decision**: A module `src-tauri/src/report/scrub.rs` replaces, in this order: the home folder (from the platform; on
Windows also with `\` and in its 8.3 form where it appears, case-insensitive) with `~`; the user name of the account (from
the environment) wherever it stands as a word with `<user>`; the host name and the device name (`hardware::hostname`) with
`<host>`; IPv4 and IPv6 addresses and MAC addresses (six pairs of hex digits, separated by `:` or `-`) with `<address>`;
e-mail addresses with `<email>`. Where two values overlap, the longer one is replaced first. Each value is also searched
URL-encoded. These five placeholders are the only ones; spec 111 research R12 uses this rule as it stands here. The user name, the host name and the device name are
replaced as whole words (the neighbours are not letters or digits) from two characters on, so `ab-cd-error.log` loses
both. A value of one character is not searched for in running text, since it would erase every such letter of the text;
a whole path segment (between `/` or `\`) equal to the user name becomes `<user>` whatever its length, so `/srv/a/report.txt`
loses the name `a`, and the home folder and the e-mail rules cover it in the home path and in addresses. This differs on purpose from
`agent_browser/redaction.rs`, whose minimum of three characters guards secrets the session itself filled.

**Rationale**: These are the personal details spec 111 FR-021 lists, with the network addresses of its research R12 (IPv4,
IPv6, MAC); spec 111 SC-012 and this spec's SC-005 test them with seeded strings. This spec owns the module while it is
built first, and spec 111 takes the same rules. One module serves both specs (FR-011).

**Alternatives considered**: `agent_browser/redaction.rs` (removes values the session itself filled, known in advance;
here the values come from the device).

**Ceiling**: a user name that is also a common word ("admin") is removed from the text as well, and a two-character name
removes every standalone token of that spelling; a one-character name is not removed outside path segments and addresses, and
personal details the device does not know (a name typed into a file name, a street) are not found at all. Scrubbing is
therefore not the last check: the preview shows every text that leaves, in full and exactly as it leaves, so the person
can see what is left before anything leaves the device (FR-010a).

## R10 The public ticket and security findings

**Decision**: `src-tauri/src/report/ticket.rs` builds the ticket draft (title from the entry, body with environment,
entry and neighbours in a fenced block) and the link to the repository's new-issue form
(`https://github.com/haex-space/haex-vault/issues/new` with `title`, `body` and the label `bug`), opened with `openUrl`.
When the link would be longer than 7 000 characters, the body in the link holds the environment and the entry only, and
the entry's text is cut (with a mark that says the full text is on the clipboard) until the whole link, counted after URL
encoding, is at most 7 000 characters; the cut is by encoded length, so text that encodes to many bytes is cut earlier. The
title of the ticket is at most 80 characters, so the room is never negative. The full draft stays in `body`, is copied to
the clipboard, and the preview says to paste it into the form. The body the link carries is `linkBody`; when the link is
shortened, the preview shows both `linkBody` and `body` in full, so nothing reaches the form that the person has not seen. The repository address is one
constant in that module.

Until spec 111's confidential channel exists, the preview says that a security finding never goes into a public ticket
and offers to copy it and open the repository's private vulnerability report
(`https://github.com/haex-space/haex-vault/security/advisories/new`). **Operator action**: private vulnerability
reporting must be switched on in the repository's settings; the quickstart checks the link.

**Rationale**: GitHub's form takes title and body from the link; servers and browsers cut long links, so a long body is
handed over through the clipboard, which works the same on every platform.

**Alternatives considered**: a saved file to attach (spec 111 does this for reports with many results; a history entry
with its neighbours fits the form); submitting through the API (needs an account token in the app; spec 111 decided the
app never submits).

## R11 Environment in a ticket

**Decision**: App version (`marketplace::app_version()`), build kind (release or debug) and architecture
(`std::env::consts`), operating system name and version (`sysinfo::System::long_os_version`, already a dependency), the
level of the diagnostic log. No device name, no vault name.

## R12 Clearing

**Decision**: "Verlauf leeren" calls spec 112's deletion of device data for the kinds `message-history` (new, registered
in `local_data/registry.rs`) and `diagnostic-log`. It is built after spec 112 US2 is merged (clarification of
2026-12-08). The extension logs keep their own deletion per extension (FR-009), so extension entries stay on the page after clearing.

## R13 Privacy of chat toasts

Incoming chat messages show as toasts (`useChatNotifications`), so their title and text are kept too, in the encrypted
vault, on this device, for at most 30 days, and they can be cleared. This follows the decision "every toast is kept";
the filters hide them when not wanted.
