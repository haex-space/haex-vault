# Data Model: One design system for haex-vault and the haextensions (the UI layer)

Nothing is stored in a database. These are the shapes the layer, the plugin and the check use.

## Token lists (`lib/tokens.ts`)

| Name                | Type                | Meaning                                                                               |
| ------------------- | ------------------- | ------------------------------------------------------------------------------------- |
| `HOST_TOKEN_NAMES`  | `readonly string[]` | CSS variable names a host may send and the user may change (the appearance's tokens). |
| `FIXED_TOKEN_NAMES` | `readonly string[]` | Colour variables the theme defines and no host sends (status colours, chart colours). |

Both hold variable names without the `--` prefix (as holzi's `TOKEN_NAMES` does). Rules:

- the two lists are disjoint;
- the union is exactly the set of colour variables declared in `theme.css` (`:root` and `.dark`);
- `HOST_TOKEN_NAMES` contains the brand roles, the neutral surfaces, `ring`, `border`, `input`, the surfaces and the
  text tokens, and the sidebar tokens that the appearance sets today, with `secondary`, `secondary-foreground`,
  `tertiary`, `tertiary-foreground`, `hover`, `hover-foreground`, `sidebar-hover`, `sidebar-hover-foreground`
  replacing `secondary`, `accent`, `sidebar-accent` of the old list (the exact list is the table in
  [contracts/theme.md](contracts/theme.md)).

## Token map (what a host tells an extension)

`Record<string, string>`: variable name (with or without `--`, see the contract) to a CSS colour value, for **one**
colour scheme. The colour scheme itself is a separate field of the context (`theme`), as today.

Validation (`parseTokenMap`): keep an entry when the name is in `HOST_TOKEN_NAMES` and the value is a colour the
validator accepts (`oklch()`, `oklab()`, `rgb()`, `hsl()`, a hex colour, a CSS colour name, `color-mix()` of the
same); drop the entry otherwise; never throw. A value that is not a string is dropped.

## Applied state (the plugin)

| Field     | Type          | Meaning                                                                                |
| --------- | ------------- | -------------------------------------------------------------------------------------- |
| `applied` | `Set<string>` | The names the plugin has set on `<html>`, so a later map can return the ones it omits. |

State transition on a new map: `names(new) \ names(applied)` are set, names in `applied` and not in the new map are
removed (back to the theme default), names in both are updated; `applied` becomes `names(new)`. An empty or missing
map removes everything the plugin set.

## Check configuration (`design-check.config.json`, per consuming repository)

| Field        | Type                         | Meaning                                                                                              |
| ------------ | ---------------------------- | ---------------------------------------------------------------------------------------------------- |
| `themeFile`  | `string`                     | Path of the theme relative to the config file; its colour literals are the definition, not findings. |
| `migration`  | `boolean`                    | Report every use of the old names `secondary`/`accent` (R5 of the research).                         |
| `include`    | `string[]` (globs, optional) | Source globs to scan; default: all `.vue`, `.ts`, `.css`, `.html` files of `git ls-files`.           |
| `exceptions` | `Exception[]`                | Declared places where a colour is allowed outside the theme.                                         |

### Exception

| Field    | Type                                                     | Meaning                                              |
| -------- | -------------------------------------------------------- | ---------------------------------------------------- |
| `path`   | `string` (a path or a glob, relative to the config file) | The file or files the exception covers.              |
| `rules`  | `Rule[]` (optional, default: all colour rules)           | Which rules the exception silences.                  |
| `reason` | `string`, non-empty                                      | Why (a game with its own palette, user pictures, …). |

An exception without a `reason`, an empty `path`, an unknown rule, or a `path` that matches no file, or that matches
files without any finding it silences, is itself a finding (rule `exception`).

## Finding

| Field     | Type                                                                                                        | Meaning                                 |
| --------- | ----------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| `rule`    | `colour-literal` \| `palette-class` \| `arbitrary-colour` \| `old-neutral` \| `token-parity` \| `exception` | Which rule found it.                    |
| `file`    | `string`                                                                                                    | Repository-relative path.               |
| `line`    | `number` (1-based)                                                                                          | Line of the finding (0 for file-level). |
| `match`   | `string`                                                                                                    | The text that matched.                  |
| `message` | `string`                                                                                                    | What to do instead (one sentence).      |

Report line: `<file>:<line>  <rule>  <match>  <message>`. Exit code `0` without findings, `1` with findings, `2` for
a usage or configuration error (no config, bad JSON, not a git checkout).

## Brand role and neutral surface (the theme)

Not data; the names and their use are the table in [contracts/theme.md](contracts/theme.md).
