# Quickstart: verifying spec 116

1. **Baseline** (before the source change): build the debug app from `main`, then use an uncommitted scratch copy of
   `scripts/e2e/scenarios/neutral-tokens-equal.test.ts` from this branch to read every name in `NAMES`, plus `tertiary`,
   in light and dark modes for both the default appearance and the scenario's tinted appearance. Save the painted values
   in the scratchpad as JSON keyed `default/light`, `default/dark`, `tinted/light` and `tinted/dark`.
2. **Model**: `pnpm check:appearance` (derive default equals the layer for 27 names; brand roles over every preset and
   custom colours in both schemes; version 1 and version 2 stored values and files).
3. **Extensions**: `pnpm check:extensions` (27 entries, the four brand tokens present).
4. **Check**: `pnpm check:design` reports zero findings; add `hover:bg-accent` to a component: one finding and exit 1; add
   `to-secondary`: no finding.
5. **Rig**: with a debug build of the branch, run
   `NEUTRAL_BASELINE_FILE=<scratchpad path> pnpm test:e2e --grep neutral-tokens-equal` against the saved JSON (every
   non-brand token equal; the four brand tokens equal the layer's), then run `pnpm test:e2e --grep appearance-basic`,
   `pnpm test:e2e --grep appearance-sync-two-devices` (the three brand rows, stored as version 2), and
   `pnpm test:e2e --grep extension-context-tokens` (the frame gets the four new entries and changes with the controls).
6. **Old data**: store a version 1 value with `accent` Blue (literal in the test) and open the vault: the primary is Blue; import
   a version 1 file: the same.
7. **By eye**: the settings page in both languages and both schemes, and the start page wordmark.
8. **Types and lint**: `pnpm lint`, `pnpm typecheck`, `pnpm typecheck:scripts`; start the CI by `workflow_dispatch`.
