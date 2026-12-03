# Data Model: The host tells extensions the colours

Nothing is stored. These are the shapes the host, the SDK and the layer share.

## Host token list (`src/lib/extensions/hostTokens.ts`)

`HOST_TOKEN_NAMES`: the 27 colour token names a host may send (names without `--`), exactly the "Brand roles" and
"Neutral surfaces and text" tables of [spec 107 contracts/theme.md](../107-design-system-tokens/contracts/theme.md).
Of these the host derives 23 in this step (research R2); `secondary`, `secondary-foreground`, `tertiary` and
`tertiary-foreground` are left out until step 3.

## Token map (the field `tokens`)

`Record<string, string>`: a token name of the host list, with `--` in front, to a CSS colour value (`oklch(...)` as the
appearance code writes them), for the scheme shown. Built once per change from `useAppearance().tokens` by
`hostTokensOf`, `{}` when there is none.

| Rule        | Value                                                                                        |
| ----------- | -------------------------------------------------------------------------------------------- |
| Keys        | `--<name>`, `<name>` in `HOST_TOKEN_NAMES`                                                   |
| Values      | finished colours, never raw choices; the same strings haex-vault applies to its own `<html>` |
| Size        | at most 64 entries of at most 120 characters each (Rust bound), 23 in practice, about 1.5 KB |
| Absent name | the extension keeps the layer's default for it                                               |

## Host context (Rust `HostContext`)

| Field    | Type                       | Meaning                                                         |
| -------- | -------------------------- | --------------------------------------------------------------- |
| `theme`  | `light`, `dark`, `system`  | as today; `system` for anything else                            |
| `locale` | string                     | as today                                                        |
| `tokens` | `BTreeMap<String, String>` | the sanitised map; a sorted map so equality and JSON are stable |

`set_context(theme, locale, tokens) -> bool` replaces the value as a whole and returns whether it changed.

## Extension context (what a frame receives)

`{ theme, locale, platform, deviceId, tokens }`: `tokens` always present, `{}` when empty. Returned by
`extension_context_get` and carried as `context` in `haextension:context:changed`.
