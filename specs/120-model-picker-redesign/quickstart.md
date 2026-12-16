# Quickstart: model picker

Work in the worktree `.worktrees/120-model-picker` (branch `feat/120-model-picker`). Every command runs through the Nix
devShell; a fresh worktree needs its dependencies first.

```bash
cd .worktrees/120-model-picker
nix develop --command pnpm install --frozen-lockfile        # once per worktree
nix develop --command pnpm check:chat-model-picker          # pure ordering, shortcuts, favorites parsing
nix develop --command pnpm check:chat-model-search          # unchanged search still passes
nix develop --command pnpm check:fields                     # allowlist without the removed popover
nix develop --command pnpm check:design
nix develop --command pnpm lint
nix develop --command pnpm typecheck
nix develop --command pnpm typecheck:scripts
nix develop --command pnpm exec prettier --write specs/120-model-picker-redesign DESIGN.md
nix develop --command pnpm format:check
```

## Manual check in the app

1. Start the app (`nix develop --command pnpm tauri:dev`), open a vault with at least two providers (one API provider and
   a CLI delegate or the local model) and open the chat.
2. Open the trigger in the composer bar: rail on the left (Favorites, providers, plus), list with a search field,
   reasoning panel on the right, profile select in the footer when more than one profile exists.
3. Click a model: it becomes the model, the picker stays open, the panel lists its levels. Click a level: the trigger
   shows it. Esc closes.
4. Star two models. Reopen: both first, in star order. Open the Favorites entry: only these. Press Ctrl+2: the second row
   is chosen and the picker closes.
5. With more than five models: five rows and "Show more"; type a few letters: all matches, with the provider name beside
   each, no shortcuts.
6. Narrow the window below the compact breakpoint: the picker is a drawer with chips, list, levels section and profile
   select, no shortcut hints.
7. In the footer, switch the approval mode (plan, manual, auto): the active option is marked and the picker stays open;
   the composer bar no longer has an approval select. The trigger shows the provider's mark, the model and the effort.
8. Disconnect the preference write (for example by making the vault read-only in a test build): a star toggle shows an
   error toast and the star returns to its old state; choosing a model still works.

## End-to-end

```bash
nix develop --command pnpm test:e2e
```

`scripts/e2e/cli.ts` builds the debug application and runs every scenario in `scripts/e2e/scenarios/`; it has no filter
by scenario name (only `--shard`, timeouts and platform options), so the two picker scenarios run with the rest. While
developing, the Node checks above are the fast loop.
