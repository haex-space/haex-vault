# Contract: `check:design`

The script `packages/haex-ui/scripts/check-design.js`, run from the root of a consuming repository. All paths in the config are relative to the directory of the config file.

## Run

```text
node node_modules/@haex-space/ui/scripts/check-design.js [--config <path>]
```

In a repository's `package.json`: `"check:design": "node node_modules/@haex-space/ui/scripts/check-design.js"`. The
default config is `design-check.config.json` in the working directory. In the layer itself the script runs from
`scripts/` with the layer's own config.

## Exit codes

| Code | Meaning                                                                                             |
| ---- | --------------------------------------------------------------------------------------------------- |
| 0    | No findings. A one-line summary goes to the output (files scanned, exceptions used).                |
| 1    | At least one finding. Every finding is one line (below).                                            |
| 2    | Usage or configuration error: no config, invalid JSON, a key of the wrong type, not a git checkout. |

## Output

One line per finding, sorted by file and line:

```text
<file>:<line>  <rule>  <match>  <message>
```

The files it reads: `git ls-files --cached --others --exclude-standard` (so a new file counts before it is committed),
the extensions `.vue`, `.ts`, `.css`, `.html`, narrowed by the config's `include` when it has one; `node_modules` is
never read. The script is plain JavaScript because Node does not strip types of files under `node_modules`. The theme file named in the config is skipped for the colour rules.

## Rules

| Rule               | Finds                                                                                                                                              | Instead                                          |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| `colour-literal`   | `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(`/`rgba(`/`hsl(`/`hsla(`/`hwb(`/`lab(`/`lch(`/`oklab(`/`oklch(`/`color(`/`color-mix(` with a literal | Use a token (`bg-primary`, `var(--primary)`).    |
| `palette-class`    | A colour utility with a Tailwind palette colour and a step (`bg-blue-500`, `dark:text-rose-300`)                                                   | Use a role or a surface token.                   |
| `arbitrary-colour` | An arbitrary-value utility whose content is a colour (`bg-[#0ea5e9]`, `text-[red]`)                                                                | Use a token.                                     |
| `old-neutral`      | With `"migration": true`: every use of `secondary` or `accent` as a utility or variable (including `sidebar-accent`)                               | Decide: neutral → `muted`/`hover`; brand → keep. |
| `token-parity`     | Not part of the script's scan; the function `checkTokenParity` in `lib/tokens.ts` and the layer's test                                             | Names on one side only.                          |
| `exception`        | An exception with no reason, an unknown rule, a path matching no file, or an exception that silences nothing                                       | Fix or remove the exception.                     |

Not flagged: `black`, `white`, `transparent`, `current`, `inherit`; `url(#…)` and `href="#…"`.

## Config file

```json
{
  "themeFile": "packages/haex-ui/assets/css/theme.css",
  "migration": false,
  "include": ["apps/**", "packages/**"],
  "exceptions": [
    {
      "path": "apps/haex-tetris/**",
      "rules": ["colour-literal", "palette-class"],
      "reason": "A game with its own palette; not a tool of the interface."
    }
  ]
}
```

- `themeFile`: required, a path relative to the config file (no absolute path, constitution II).
- `migration`: optional, default `false`.
- `include`: optional globs.
- `exceptions`: optional list; each needs `path` and a non-empty `reason`; `rules` is optional and defaults to all
  colour rules (`colour-literal`, `palette-class`, `arbitrary-colour`).

## Tests of the check (FR-024)

`tests/fixtures/` holds one source per violation kind and one clean source; `design-check-rules.test.ts` asserts the
exact findings (rule, file, line) and none for the clean one; `design-check-config.test.ts` asserts the exit codes and
the `exception` findings. The check completes on the haextension repository in under 30 seconds (SC-005), measured in
stage C.
