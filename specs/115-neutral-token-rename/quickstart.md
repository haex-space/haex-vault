# Quickstart: verify the rename

Run from the repository root on the change's branch, with a Linux debug build for the rig.

## 1. The check

1. `pnpm check:design`. Expected: 0 findings, exit 0.
2. Add `hover:bg-accent` to a class list in `src/components/wm/Launcher.vue`, run again. Expected: one `old-neutral`
   finding with file and line, exit 1. Remove it.
3. Remove the exception from `design-check.config.json`. Expected: 22 `colour-literal` findings. Restore it.

## 2. Painted values before and after

1. On `main` the scenario does not exist yet. Build the debug application from `main` and capture the painted values
   of the old names with a scratch scenario kept outside the repository (task T002): for each name, a `div` with
   `background: var(--name)` read through `getComputedStyle`, in both schemes (`settings.appearance.setColorScheme`),
   at the default appearance and with the tints set (`settings.appearance.set`). Write the table as JSON, keyed
   `default/light`, `default/dark`, `tinted/light`, `tinted/dark`, to a file outside the repository.
2. On the change's branch, build and run
   `NEUTRAL_BASELINE_FILE=<that file> node scripts/e2e/cli.ts --app <binary> --grep neutral-tokens-equal`.
   The scenario fails when the file is missing, or lacks a state or an old name.
3. Expected: for every neutral token, light and dark, default and tinted, the two tables are equal to six places
   (`hover` against the old `accent`, `sidebar-hover` against the old `sidebar-accent`).

## 3. The tints

In settings, appearance: change the component tint. Expected: quiet surfaces, hover and the sidebar hover change in
the same frame; the primary does not; no brand `secondary` appears as a grey.

## 4. By eye

Open the chat list, the file list, the dock, the launcher and a menu. Hover and select a row in the light and the
dark scheme. Expected: the same highlight as before.

## 5. Extensions

Open an extension that follows the host. Expected: the neutral values it shows are the host's; the map has the same
entries as before (`check-extensions-host-tokens`).

## 6. The repository's checks

`pnpm check:appearance`, `pnpm check:extensions`, `pnpm lint`, and the
end to end scenarios `appearance-basic`, `appearance-sync-two-devices`, `extension-context-tokens`.
