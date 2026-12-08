# Data model: the token names

No stored data changes (FR-005). The "data" of this change is the vocabulary of tokens.

## Renamed neutral tokens

| Old name (host today)            | New name (layer)                              | Written by control |
| -------------------------------- | --------------------------------------------- | ------------------ |
| `accent`                         | `hover`                                       | component          |
| `accent-foreground`              | `hover-foreground`                            | text               |
| `sidebar-accent`                 | `sidebar-hover`                               | component          |
| `sidebar-accent-foreground`      | `sidebar-hover-foreground`                    | text               |
| `secondary` (neutral)            | dropped; `muted` carries the value            | component          |
| `secondary-foreground` (neutral) | dropped; `muted-foreground` is the quiet text | text               |

`muted`, `muted-foreground`, `input`, `border`, `sidebar-border` and the surfaces keep their names.

## Brand roles (not derived here)

`secondary`, `secondary-foreground`, `tertiary`, `tertiary-foreground`: the layer's defaults show in the host; the
appearance code writes none of them until step 3b.

## Appearance (stored, unchanged)

`{ accent, window, container, component, text }` with the presets of spec 035. The control `accent` drives
`primary`, `ring`, `sidebar-primary`, `sidebar-ring` and their foregrounds, as before.

## Contract with extensions (unchanged)

The map of spec 108: `{ '--name': value }` for the names in `HOST_TOKEN_NAMES`. Entry for entry the same before and
after this change (SC-004).
