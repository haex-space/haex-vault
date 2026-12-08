# Research: haex-vault moves to the renamed neutral tokens

Facts were read from the repository and from the layer (haextension) on 2026-12-07.

**Implementation update (2026-12-08)**: PR #1319 published `@haex-space/ui@0.3.1` to the package registry and
merged its use in this repository. This PR now consumes that package; `pnpm-lock.yaml` records the exact package
version and tarball integrity. The GitHub SHA and dependency experiments below document the planning spike, not the
current dependency source.

## R1. Which layer revision

**Decision**: pin `ui-v0.3.1`, commit `1ee8aa8f630cee11351301654c510e8ee2bb93a3` (full SHA, constitution IV). It differs from `ui-v0.3.0` (`23b5d551…`) in one comment: `apply-host-tokens.ts` uses `@ts-ignore` instead of `@ts-expect-error`, because the host's `pnpm typecheck` (Nuxt allows `.ts` imports) failed with TS2578 on the older directive.

**Rationale**: It is the layer's release (`chore(haex-ui): release 0.3.0`, `7446dbf1`, is the last commit that touches
the package) and contains all of step 1 (spec 107: theme with the roles and the neutral rename, the plugin, the check,
`DESIGN.md`). The host's current pin is `b46f67d86a…`; 20 commits of the layer lie between them, among them the
rename of the layer's own components (`1bb1dd62`), additive components (`ShadcnCollapsible`, `ShadcnAlert`,
`UiEntityTile`, `UiRoomCard`) and fixes.

**Alternatives**: the first commit with the rename (`22c5b91b`): smaller diff, but it lacks the check, which this change
needs; a later `main`: unreleased.

## R2. How the host reads the layer's theme without a copy

**Finding**: Today the host extends the layer with `extends: ['github:haex-space/haextension/packages/haex-ui#<sha>']`.
Nuxt fetches that into `node_modules/.c12/github_haex_space_<random>`; the name is random per fetch. A stylesheet
`@import` cannot name it, which is why `tailwind.css` carries a copy of the layer's theme (and a `@source` glob over
`.c12`). The copy is what keeps the old names alive. A second effect seen on 2026-12-07: two Nuxt processes on the same
`node_modules` (a dev server and a build) remove each other's clone and the build produces a page without the layer's
components.

**Decision (option A)**: add the layer as a pinned development dependency
(`pnpm add -D "github:haex-space/haextension#<sha>&path:/packages/haex-ui"`, the form its README documents), extend
`'@haex-space/ui'` by package name, import `@haex-space/ui/assets/css/theme.css` in the stylesheet and point the
Tailwind `@source` at the package's components. The check script is then `node_modules/@haex-space/ui/scripts/check-design.js`,
from the same pin. One mechanism gives the theme, the components and the check, with a stable path.

**Fallback (option B)**: keep `extends: github:…` and the stylesheet copy, renamed. It meets the rename but not the
removal of duplicates (FR-001), so it is a fallback only if the spike fails (peer dependencies of the layer, a pnpm
git-subdirectory dependency in CI, the Android build). The layer's check script then has no stable path (it lies in the
clone with the random name), so B adds one small wrapper, `scripts/run-design-check.ts`, that finds the newest
`node_modules/.c12/github_haex_space_*/scripts/check-design.js` and runs it with the host's configuration; `check:design`
calls the wrapper. Only B has this file.

**Alternatives rejected**: a git submodule or a vendored copy (a second source of truth); a Nuxt `css` entry pointing at
the clone (needs the random path).

**Verified in T003 (2026-12-07)**: the initial GitHub dependency experiment worked. `pnpm add -D "github:haex-space/haextension#23b5d551…&path:/packages/haex-ui"` installs `@haex-space/ui 0.3.0` with `assets`, `components`, `lib`, `plugins` and `scripts`; `extends: ['@haex-space/ui']` and `@import '@haex-space/ui/assets/css/theme.css'` resolve, `pnpm generate` builds, the generated CSS holds `--hover` and `--sidebar-hover`, and the check runs from `node_modules/@haex-space/ui/scripts/check-design.js`. pnpm warns that the layer wants `@vueuse/core ^14.1` and the host has 15.1 (a warning, no failure). This experiment was superseded by PR #1319's registry package.

**To verify in T003** (done, see above): `pnpm install` of the git subdirectory dependency in CI and on a clean checkout; `pnpm generate`
produces the layer's components; the stylesheet import resolves; the e2e build is unchanged.

## R3. What the host's stylesheet keeps

Compared declaration by declaration (`:root` and `.dark`) with the layer's `theme.css` at `ui-v0.3.0`:

- Equal in value: every colour token, `--radius`, `--spacing`, the `@theme inline` map, the compact mode (the layer's
  version was drawn from the host's), the base layer rule.
- Differ only by the rename: `--accent*`, `--sidebar-accent*` (host) against `--hover*`, `--sidebar-hover*` (layer);
  `--secondary*` (host: neutral) against `--secondary*` (layer: brand), plus `--tertiary*` (layer only).
- Only in the host: `--brand-from` / `--brand-to` (the wordmark gradient) and their `--color-brand-*` entries, the
  safe-area and keyboard classes (spec 043), `.chat-markdown`, and the dialog scroll gutter rule.

**Decision**: the stylesheet keeps those host-only parts and imports the layer's theme for the rest. Any rule of the
host's compact-mode block that has no counterpart in the layer's block stays (read in T006, not assumed).

## R4. The rename by meaning

The check finds 40 old neutral uses in 25 files: 39 times `bg-accent` and once `text-accent-foreground`; no neutral
`secondary` class and no `sidebar-accent` class in `src/` components. In every place `bg-accent` is a hover or selected
state of a row or a tile (`hover:bg-accent`, `'bg-accent': active`), so the mapping is `hover:bg-hover` and
`bg-hover`. The CSS variables `--accent`, `--accent-foreground`, `--sidebar-accent*` live in `tailwind.css` and in
`src/lib/appearance/`. The brand `secondary` has no use in the host today, so nothing keeps `secondary`.

Dynamic class names and the rig scenarios are not seen by the check (it reads `src/**`); a search for
`--accent`, `--secondary`, `sidebar-accent` and `'accent'` token keys in `scripts/` and `src/lib/` closes the gap.

## R5. The appearance code

The "component" control writes `secondary`, `muted`, `accent`, `input`, `border`, `sidebar-accent`, `sidebar-border`; the
"text" control writes the matching foregrounds (`src/lib/appearance/tokens.ts`). After the rename it writes `muted`,
`hover`, `input`, `border`, `sidebar-hover`, `sidebar-border` and the foregrounds `hover-foreground`,
`sidebar-hover-foreground`, `muted-foreground`; the neutral `secondary` and `secondary-foreground` are dropped from the
table and from the contrast pairs (the layer's brand `secondary` is not derived until step 3b, and `muted` equals the old
neutral `secondary` in value, so the pair `foreground`/`secondary` is covered by `foreground`/`muted`). The control
named `accent` (primary) keeps its name; it is a control, not a token. Stored appearance holds controls, not token
names, so nothing stored changes.

The shim in `src/lib/extensions/hostTokens.ts` (`RENAMED`, `NEUTRAL_SECONDARY`) exists only because source names differed
from the layer's; with the new source names the map is `HOST_TOKEN_NAMES.includes(name)` and the same entries result.

## R6. The check in the repository

The layer's script takes `--config <file>`; paths are relative to the file; the files come from `git ls-files`. The
configuration has `themeFile`, `migration`, `include` and `exceptions` (a path glob, an optional rule list, a mandatory
reason). It has no switch for its colour rules; an exception naming `colour-literal`, `palette-class`,
`arbitrary-colour` is the way (FR-008, clarified 2026-12-07). An exception that silences nothing is reported, which is
the reminder to remove it. Other `check:*` scripts are `package.json` scripts run by one CI step each
(`.github/workflows/ci.yml`); `check:design` follows that pattern. The baseline run on `src/**` with migration on:
62 findings (40 `old-neutral`, 22 `colour-literal`).

Pushing a workflow change needs the `haexmas` GitHub account.

## R7. Equality is measured, not assumed

The painted value of each neutral token is read in the rig (`document.createElement` with `background: var(--token)`,
`getComputedStyle`), in both schemes, at the default appearance and with a tinted one (`component` and `text` set),
before (on `main`) and after. The two tables must be equal for every neutral token; the new names map to the old ones
(`hover` to `accent`, `sidebar-hover` to `sidebar-accent`, `muted` to `muted`). Float noise in the last digit of
`oklch(...)` (seen as `27.325001` against `27.325`) is compared to six places. The rig runs on Linux with a debug build;
the front end embedded in it must be built from a tree whose layer resolves (the 2026-12-07 finding in R2).

## R8. Landing

The constitution forbids squash-merge; the pull request is rebase-merged. The commits follow Conventional Commits.
