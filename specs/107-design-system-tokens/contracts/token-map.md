# Contract: the token map and the plugin

What a host tells an extension and what the layer does with it. The host's side (the SDK field, the Rust context, the
derivation) is steps 2 and 3 of the design; this contract is what they must meet.

## The map

- A flat object: CSS variable name to CSS colour value, for the **current colour scheme only**.
- Names: the entries of `HOST_TOKEN_NAMES` (`lib/tokens.ts`). They are written without the `--` prefix in the list;
  a map may carry them with or without it (`"primary"` and `"--primary"` are the same entry), the plugin normalises.
- Values: a CSS colour (`oklch(…)`, `oklab(…)`, `rgb(…)`, `hsl(…)`, a hex colour, a CSS colour name, `color-mix(…)`
  of those). The host sends finished values; the layer derives nothing.
- The colour scheme stays a separate field (`theme`: `light` | `dark` | `system`), as in `ApplicationContext`
  today; `system` is resolved by the host, which sends the values for what is shown.
- Where it travels (the context of `extension_context_get` and `haextension:context:changed`): the field is called
  `tokens`. The layer reads it from `$haexVault.state.value.context.tokens`.

## The plugin (`plugins/apply-host-tokens.client.ts`)

| Situation                                        | Behaviour                                                                              |
| ------------------------------------------------ | -------------------------------------------------------------------------------------- |
| No `$haexVault` or no `context.tokens`           | Does nothing; the theme's defaults stay.                                               |
| First map                                        | Sets each valid, known entry as `--name` on `document.documentElement.style`.          |
| A changed map                                    | Sets new and changed entries; removes the properties it set before that the map lacks. |
| The same map again                               | No visible change (idempotent).                                                        |
| An unknown name, a non-string, an invalid colour | That entry is dropped silently; the others apply. No error to the person.              |
| A map for the other colour scheme                | Replaces the previous one completely (removal of omitted names, update of the rest).   |
| An empty map or `tokens` removed                 | Removes everything the plugin set.                                                     |

It reads and writes nothing else: no storage, no network, no other element. It never removes a property it did not
set. An extension opts in by extending the layer; one that does not, or an SDK-less app, is unaffected.

## Functions (`lib/tokens.ts`, pure)

| Function                            | Purpose                                                                         |
| ----------------------------------- | ------------------------------------------------------------------------------- |
| `parseTokenMap(input: unknown)`     | Returns the valid, known entries as `Record<string, string>` (names with `--`). |
| `applyTokens(el, next, applied)`    | Applies `next` to `el.style`, returns the new applied set; the plugin's core.   |
| `checkTokenParity(themeCss, lists)` | Returns the differences between a theme's colour variables and the lists.       |

`applyTokens` takes the element so the tests can pass a stub with a `style` object.
