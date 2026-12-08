# Contract: the host's check for old neutral class names

`scripts/check-old-neutral-names.ts`, run by `pnpm check:design` after the layer's check
(`node node_modules/@haex-space/ui/scripts/check-design.js && node --test scripts/check-old-neutral-names.ts`).

## Matches (a finding)

A utility prefix (`bg`, `text`, `border`, `ring`, `ring-offset`, `outline`, `from`, `via`, `to`, `fill`, `stroke`,
`divide`, `decoration`, `shadow`, `caret`, `placeholder`) followed by `accent`, `accent-foreground`, `sidebar-accent` or
`sidebar-accent-foreground`, with any variant chain (`hover:`, `dark:`, `data-[state=open]:` …) and an optional `/opacity`;
and the variables `var(--accent)`, `var(--accent-foreground)`, `var(--sidebar-accent)`,
`var(--sidebar-accent-foreground)`.

## Never matches

`primary`, `secondary`, `tertiary`, `muted`, `hover`, `sidebar-hover` and any word that merely contains `accent` as part of
another name (`accentColor`, `data-accent`, a comment sentence).

## Scope and output

Files `src/**/*.{vue,ts,css}`. One line per finding: `file:line  old-neutral-name  <text>  <what to use>`. Exit code 1 with
any finding (a failing `node --test`), 0 without. The matcher is unit-tested with positive and negative cases in the same
file.
