# Quickstart: Manage the data that stays on a device

How to see the feature work once it is built.

1. Open a vault that has been used for a while. Settings, then "Data on this device".
2. The page lists the kinds with their sizes. The sizes add up to the total at the top. A protected kind (for example
   the keys of this device) shows its reason and has no button.
3. Pick "Diagnostic log", choose delete. The confirmation says the log is gone and a new one starts. Confirm. The size
   falls to a few bytes, and the report says how much space was freed.
4. Pick "Downloaded models" (shared). The confirmation says other vaults lose them too, and imported GGUF files must be re-imported.
5. Choose "Delete everything that may be deleted". One confirmation lists each loss; shared kinds are a separate switch.
6. The app keeps working: lock and unlock, open a chat, the log writes again.

Checks that run without the page:

```text
cargo test --manifest-path src-tauri/Cargo.toml --lib local_data # classification, deletion, protection, interruption
node --test src/lib/localData.test.ts    # grouping, totals, confirmation texts
pnpm test:e2e --grep local-data-clear     # the page against a real vault (CI: workflow_dispatch e2e_scenario)
```

To see the guarantee of FR-007 fail: add a migration that creates `x_no_sync`;
`cargo test --manifest-path src-tauri/Cargo.toml --lib local_data::registry` names the table and the file to edit.
