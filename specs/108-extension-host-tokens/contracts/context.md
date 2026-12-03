# Contract: the context, the command, the event, the SDK type

## `extension_host_context_set` (haex-vault's window only)

Before: `{ theme: string, locale: string }`. After:

| Parameter | Type                     | Meaning                                                            |
| --------- | ------------------------ | ------------------------------------------------------------------ |
| `theme`   | string                   | `light`, `dark` or `system`, as today                              |
| `locale`  | string                   | as today                                                           |
| `tokens`  | object, string to string | the token map (data-model.md); `{}` for none; required, no default |

Rust sanitises `tokens` (at most 64 entries; a key matches `^--[a-z0-9][a-z0-9-]{0,47}$`; a value is 1 to 120
characters from `[A-Za-z0-9 .,%/()#+-]`; an entry that fails is dropped), stores the whole context, and when it
differs from the stored one sends the event below to every open frame. An unchanged context sends nothing. With no
open vault it stores and sends nothing. Callable only by haex-vault's own window: the bridge's allowlist is unchanged
and has no method that sets the context (FR-011).

## `extension_context_get` (a frame, through the bridge)

Answers `{ theme, locale, platform, deviceId, tokens }`. `tokens` is always an object.

## `haextension:context:changed` (to every open frame)

`{ context: { theme, locale, platform, deviceId, tokens } }`: the whole new context, as before plus `tokens`. The SDK
replaces its context with it and notifies its subscribers.

## SDK type (`haex-space/vault-sdk`, `src/types.ts`)

```ts
export interface ApplicationContext {
  theme: 'light' | 'dark' | 'system'
  locale: string
  platform: /* unchanged */
  deviceId: string | undefined
  /** Colour token values of the host for the scheme shown: variable name (with `--`) to CSS colour. Data only:
   * the SDK applies nothing. Absent with a host that does not send it. */
  tokens?: Record<string, string>
}
```

A minor version (a new optional field).

## The layer (spec 107, for reference)

The plugin of haextension#196 reads `$haexVault.state.value.context.tokens`, keeps the names of
`HOST_TOKEN_NAMES` with a valid colour, sets them on `<html>`, and removes what a later map omits.
