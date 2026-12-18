# Quickstart: validate Stage A

## Prerequisites

- A worktree `.worktrees/121-a-provider-views` with `pnpm install` done (a real install, no symlinked `node_modules`).
- The nix dev shell (`nix develop`) for the Tauri dev app; the first start can fail on Vite dependency optimization, restart it.

## Checks without a browser

```text
pnpm check:provider-rows && pnpm check:cli-tools && pnpm check:settings && pnpm check:templates
pnpm typecheck:scripts && pnpm lint
```

Expected: all green; `check:provider-rows` covers every state of the table in research R2 and the wording of today's row.

## Live (`pnpm tauri:dev:cuda`)

1. Open Settings → KI → Anbieter. See one list: Claude Code, Codex, Abacus AI, any endpoints, then the local models. No row
   has an action button; each has a state line and a chevron.
2. Click Codex (not installed): its view shows install with the download size; install; progress and cancel appear in the
   view; the row of the list shows the new state after going back.
3. Click Claude Code (connected): status, setup, account, models. "Reconnect" opens the sign-in dialog; "Refresh models" runs.
4. In a vault with an endpoint, click its row: the endpoint page opens as before.
5. Narrow the window to phone width: one column, no horizontal scroll, every action reachable.
6. Remove a provider from its view: the confirmation names program and connection; after it, the row says "Not installed".

## E2E

`cli-tools-install`, `cli-tools-update` (unchanged flow, open the row first) and the new `provider-views` scenario (list shows
the states, a row opens its view, back returns, the endpoint row opens the endpoint page). E2E runs only on `main` or by
`workflow_dispatch` on the branch (`gh workflow run ci.yml --ref <branch>`).
