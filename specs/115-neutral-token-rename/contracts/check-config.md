# Contract: the host's design check configuration

`design-check.config.json` at the repository root, read by the layer's script
(`node node_modules/@haex-space/ui/scripts/check-design.js`, spec 107 contracts/check-design.md).

## Shape

```json
{
  "themeFile": "src/assets/css/tailwind.css",
  "migration": true,
  "include": ["src/**"],
  "exceptions": [
    {
      "path": "src/**",
      "rules": ["colour-literal", "palette-class", "arbitrary-colour"],
      "reason": "The colour literals of the host are decided in a follow-up (spec 115, FR-008); the old-neutral rule stays on."
    }
  ]
}
```

## Rules

- `migration` is `true` and stays `true` after the rename (FR-007), so the check keeps reporting old names.
- The exception names the three colour rules, so the rule for the old neutral names is not silenced (FR-008).
- When the follow-up has moved or excepted the 22 literals, the exception silences nothing; the check then reports it
  and it is removed.
- Exit code 0 only without findings; the script is `check:design` in `package.json` and one step of CI.
- No absolute or machine-local path appears in the file (constitution II).

## Expected results

| State                                                         | Result                                                                |
| ------------------------------------------------------------- | --------------------------------------------------------------------- |
| Before the rename, `migration: true`, no exception            | 62 findings (40 `old-neutral`, 22 `colour-literal`)                   |
| With the exception, before the rename                         | 40 `old-neutral`, exit 1                                              |
| After the rename, `migration: true`                           | 0 findings, exit 0                                                    |
| After the rename, `migration: false`                          | 0 findings, exit 0                                                    |
| After the rename, `migration: false`                          | 0 findings, exit 0, but a new `hover:bg-accent` is no longer reported |
| After the rename, `migration: true` (this change's end state) | 0 findings, exit 0; a new `hover:bg-accent` is `old-neutral`, exit 1  |

The layer's script runs the old-neutral rule only while `migration` is true (spec 107 FR-020, `rules.js`). The host
therefore ends this change with `migration: true`; a use of the brand `secondary` in the host (step 3b) is the moment to
turn it off, together with an `old-neutral` exception or a rename of that use. This differs from the description of the
change, which said to set the flag to false at the end (decision for the operator).
