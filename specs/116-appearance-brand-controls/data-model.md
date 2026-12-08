# Data Model: appearance version 2

## Appearance (version 2)

| Field        | Type                          | Default (light and dark) | Drives                                                                                  |
| ------------ | ----------------------------- | ------------------------ | --------------------------------------------------------------------------------------- |
| `v`          | `2`                           | 2                        |                                                                                         |
| `primary`    | `ColorChoice` (brand presets) | `{ preset: 'sky' }`      | `primary`, `primary-foreground`, `ring`, `sidebar-primary(-foreground)`, `sidebar-ring` |
| `secondary`  | `ColorChoice` (brand presets) | `{ preset: 'fuchsia' }`  | `secondary`, `secondary-foreground`                                                     |
| `tertiary`   | `ColorChoice` (brand presets) | `{ preset: 'gold' }`     | `tertiary`, `tertiary-foreground`                                                       |
| `window`     | `ColorChoice` (tint presets)  | `{ preset: 'cool' }`     | `background`                                                                            |
| `container`  | `ColorChoice` (tint presets)  | `{ preset: 'cool' }`     | `card`, `popover`, `sidebar`                                                            |
| `component`  | `ColorChoice` (tint presets)  | `{ preset: 'cool' }`     | `muted`, `hover`, `input`, `border`, `sidebar-hover`, `sidebar-border`                  |
| `text`       | `ColorChoice` (tint presets)  | `{ preset: 'cool' }`     | the foregrounds                                                                         |
| `windowHint` | boolean                       | false                    | the active-window border follows `primary`                                              |

`ColorChoice` is `{ preset: id }` or `{ custom: '#rrggbb' }` (lower case when stored), as in spec 035.

## Version 1 (read only)

`v: 1`, fields `accent`, `window`, `container`, `text`, `component`, `windowHint`. Read as version 2 with
`primary = accent`, `secondary` and `tertiary` the defaults.

## Presets

`BRAND_PRESETS` = sky, teal, blue, violet, pink, **fuchsia**, red, orange, yellow, **gold**, green, neutral
(`fuchsia`: h 322, c 0.21, `cDark` 0.2; `gold`: h 90, c 0.17, `cDark` 0.16). `TINT_PRESETS` is unchanged.

## Brand start lightness (per role and scheme)

| Role        | Light | Dark |
| ----------- | ----- | ---- |
| `primary`   | 0.65  | 0.7  |
| `secondary` | 0.62  | 0.74 |
| `tertiary`  | 0.84  | 0.86 |

## Adjustment

`{ control, kind: 'lightness' | 'chroma', reason: 'brand-contrast' | 'text-contrast' }`; `control` is any of the seven.
