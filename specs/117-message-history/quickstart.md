# Quickstart: Message history

Manual checks for a built app (`pnpm tauri:dev` in the nix devshell, or a release build). Automated tests are listed in
the tasks; these steps prove the feature end to end.

## Prerequisites

- A test vault that can be unlocked, one installed extension that writes to its log (a test bundle, see the extension
  docs), and a haex-vault 2.x (Legacy) file with damaged titles, which the password import refuses and logs a cause for
  (built as in spec 098 T016, `src-tauri/tests/diagnostic_log_failure_trace.rs`, used in step 2 of its quickstart).
- For M6: the repository's private vulnerability reporting switched on (research R10).

## M1 Missed toasts are listed (US1, SC-001)

1. Unlock the vault. Cause a success (save a setting that toasts), a warning, an error (import the damaged legacy file) and an
   extension notification inside the window.
2. Wait until every toast is gone. Open Settings → Allgemein → Meldungen.
3. Expected: all four are listed newest first with time, kind as text, origin and full text; the extension's toast names
   the extension.
4. Close the app, start it, unlock: the same entries are still there.

## M2 Cause next to the toast, lines without a toast (US2, SC-003)

1. Repeat the failed import of the damaged legacy file. Open its entry.
2. Expected: the `WARN` line "reading the haex-vault 2.x file failed" with its cause stands within the neighbours
   (±10 s), marked as a log line with its module.
3. Make the extension write an error to its log without a toast: it is listed with source "Erweiterung" and its name.

## M3 Filters and search (US3)

Combine kinds, sources and a search word; each narrows the list; a combination that hides everything shows the empty
line with "Filter zurücksetzen". Leave the page and come back: the filters stay. Then choose "Filter zurücksetzen": the
full list is back (M5 and later steps need the entries visible).

## M4 Nothing before the unlock

Try a wrong passphrase on the start screen (a toast shows), then unlock correctly. Expected: that toast is not listed.

## M5 Ticket preview (US4, SC-005, SC-006)

1. Put the user name and the host name into a file name, make an error toast that names it.
2. Open its entry → "Ticket öffnen". Expected: the preview shows environment, entry and neighbours; neither the user name,
   the home folder nor the host name appears. Nothing has opened or been copied yet.
3. "Öffentliches Ticket": the browser opens the repository's new-issue form with title and body filled. With a long
   neighbourhood the page says the full text is on the clipboard; pasting it completes the body. Title, prefilled body
   and pasted text are each exactly what the preview showed.
4. "Kopieren": the clipboard holds the full draft (`body`), as the preview shows it.

## M6 Security finding

In the preview, the security hint is visible; its link opens the private vulnerability report form of the repository.

## M7 Bounds and reach

Fill more than 500 toasts (a dev loop): the page holds the newest 500 and says how far back toasts and log lines reach.

## M8 Clearing (US5, after spec 112 US2)

"Verlauf leeren" → the dialog names toasts and diagnostic log of this device and that it is permanent → confirm. The list
holds no toast and no log line from before the clearing, and none after a restart; the extension's entries from M2 are still
there (they have their own deletion); new toasts appear again.

## M9 Phone

On Android, M1, M3 and M5 pass the same; the ticket form opens in the system browser.
