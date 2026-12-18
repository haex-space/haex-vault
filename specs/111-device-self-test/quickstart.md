# Quickstart: Device self-test

1. Download the `published-test-vault` artifact from the latest successful CI run and import `haex-selftest.db` with the
   paired passphrase in `passphrase.txt`; or
   open any vault and declare it a test vault on the developer page (a banner then names it).
   The published vault never syncs, links a device, shares or chats with contacts (its device keys are public): those
   actions are refused with a reason and it opens no connection.
2. Settings, extensions: switch developer mode on. A category "Entwickler" appears.
3. Developer, self-test: the suites and their checks are listed. Install the test extension when the page offers it.
4. Start. Results arrive as the checks end. A failure shows what was tried and what was seen.
5. Save the report: a `.json` for programs, a `.txt` for people. Share it: a public ticket (scrubbed summary, you attach the
   file) or the private channel (you see what is sent, then a receipt).
6. Delete a run, or all results, from the same page.

Merging several devices:

```text
node scripts/merge-selftest-reports.ts report-linux.json report-windows.json report-macos.json report-phone.json
```

Checks that run in CI:

```text
cargo test --lib selftest                 # gate, engine, report, scrub, seal, sync digest
node --test scripts/merge-selftest-reports.test.ts
pnpm test:e2e selftest-run                # a run of the app's own suites in a declared vault
```
