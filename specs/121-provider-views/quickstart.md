# Quickstart: validate Stage A

## Prerequisites

- A worktree `.worktrees/121-a-provider-views` with `pnpm install` done (a real install, no symlinked `node_modules`).
- The nix dev shell (`nix develop`) for the Tauri dev app; the first start can fail on Vite dependency optimization, restart it.

## Checks without a browser

```text
pnpm check:provider-rows && pnpm check:provider-search && pnpm check:cli-tools && pnpm check:settings && pnpm check:templates
pnpm typecheck:scripts && pnpm lint
```

Expected: all green; `check:provider-rows` covers every state of the table in research R2 and the wording of today's row.

## Live (`pnpm tauri:dev:cuda`)

1. Open Settings → KI → Anbieter. See one list: Claude Code, Codex, Abacus AI, any endpoints, then the local models. No row
   has an action button; each has a state line and a chevron.
2. Click Codex (not installed): its view shows install with the download size; install; progress and cancel appear in the
   view; the row of the list shows the new state after going back.
3. Click Claude Code (connected): status, setup, account, models. "Sign out" and "Sign in" work, favorites stay; "Refresh models" runs.
4. In a vault with an endpoint, click its row: the endpoint page opens as before.
5. Narrow the window to phone width: one column, no horizontal scroll, every action reachable.
6. Remove a provider from its view: the confirmation names program and connection; after it, the row says "Not installed".
7. Switch a provider off with the switch at the end of its Status row (the list row has none and says "Switched off") and give it a display name in its view (stage B); sign a subscription provider out (stage C): the confirmation names grants and profile membership, and after it the models, grants, default model and profile membership of that provider are gone (FR-019) while earlier chats still show their model.
8. Open an endpoint: the first group has the status line with "Refresh models" and the delete button, then display name,
   address and access key. Type `192.168.1.20:11434` into the address and press Enter: the problem stands under the field and
   nothing is stored. Type an address nobody listens on: it is stored, a toast says the models could not be read, the old models
   stay. Type the right address: the models are read. The key row says whether a key is stored and never shows it; a new key
   replaces it, "Remove key" removes it. Delete asks and names grants and profile membership.
9. Open a provider with models: the Models group says how many models, favorites and hidden ones there are, with "Enable all",
   "Disable all" and a filter. Star a model (it moves to Favorites and shows in the picker's favorites), switch another off (it
   moves to the Hidden group and leaves the picker, the search and the extension model lists; a chat already using it keeps
   working), refresh (it stays hidden). Add a model by its identifier: it is offered like a listed one, survives a refresh, can
   be renamed and removed; an identifier that is listed already is explained under its field. Switch every model off: the
   provider has no entry in the picker's rail and the view says so.
10. At the end of the list open "Add provider": it offers the vendors that are not connected yet and "OpenAI-compatible server".
    A vendor opens its view and stores nothing. The server opens a short form: a wrong address stays under its field and creates
    nothing; "Cancel" closes the form; a right address creates the provider, reads its models and opens its view (an address
    nobody listens on creates it too, opens its view and a toast names the reason). Type a provider's name or its maker ("Codex", "Anthropic",
    the name of an endpoint) into the settings search: the result opens that provider's view.

## E2E

`cli-tools-install`, `cli-tools-update` (unchanged flow, open the row first) and the new `provider-views` scenario, and `provider-enabled` (stage B) and `provider-connection` (stage D: address problem, failed read keeps models, key write-only) and `provider-models` (stage E: hide, refresh, add, enable and disable all, remove) and `provider-add` (stage F: the offer, a vendor stores nothing, a wrong address creates nothing, a right one creates and opens the view) (list shows
the states, a row opens its view, back returns, the endpoint row opens the endpoint page). E2E runs only on `main` or by
`workflow_dispatch` on the branch (`gh workflow run ci.yml --ref <branch>`).
