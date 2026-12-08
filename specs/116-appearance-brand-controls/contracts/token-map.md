# Contract: tokens the controls drive and the map for extensions

Extends `specs/035-appearance-and-fields/contracts/token-map.md` and spec 108.

## Tokens by control

| Control     | Tokens                                                                                                   |
| ----------- | -------------------------------------------------------------------------------------------------------- |
| `primary`   | `primary`, `primary-foreground`, `ring`, `sidebar-primary`, `sidebar-primary-foreground`, `sidebar-ring` |
| `secondary` | `secondary`, `secondary-foreground`                                                                      |
| `tertiary`  | `tertiary`, `tertiary-foreground`                                                                        |
| tints       | unchanged (spec 115)                                                                                     |

The set of derived tokens grows from 23 to 27 names.

## Pairs

Text pairs (at least 4.5:1) gain `secondary-foreground` on `secondary` and `tertiary-foreground` on `tertiary`. Control
pairs (3:1) stay for `primary` and `ring` only.

## Map for extensions

`hostTokensOf` keeps its code. `HOST_TOKEN_NAMES` already lists the four new names, so the map holds 27 entries, each the
value painted on the host's page for the scheme on screen. The test that said no `secondary` or `tertiary` value is
present now says all four are present and none is a grey.

## Defaults

`derive(DEFAULT_APPEARANCE, scheme)` equals the layer's `theme.css` for all 27 names in both schemes (the existing test
covers 23).
