# Contract: the theme (names, roles, defaults)

The tokens of `packages/haex-ui/assets/css/theme.css`. Names are CSS variables; each has a utility colour of the same
name (`bg-primary`, `text-muted-foreground`, `border-border`, …) through `@theme inline`. Values are in the CSS and
are not repeated here (spec FR-017, SC-007); only the defaults' origin is named.

## Brand roles (the user may change; sent by the host)

| Token                                                           | Use                                                      | Default                   |
| --------------------------------------------------------------- | -------------------------------------------------------- | ------------------------- |
| `primary`                                                       | Main action, active selection, links                     | Sky (holzi's `--primary`) |
| `primary-foreground`                                            | Content on `primary`                                     | by contrast               |
| `secondary`                                                     | Second emphasis: secondary actions, badges, gradient end | Fuchsia (was `brand-to`)  |
| `secondary-foreground`                                          | Content on `secondary`                                   | by contrast               |
| `tertiary`                                                      | Third emphasis: hints, charts, rare accents              | Amber (research R7)       |
| `tertiary-foreground`                                           | Content on `tertiary`                                    | by contrast               |
| `ring`                                                          | Focus ring (follows `primary`)                           | = `primary`               |
| `sidebar-primary`, `sidebar-primary-foreground`, `sidebar-ring` | The same in the sidebar                                  | = `primary` pair, `ring`  |

## Neutral surfaces and text (the user may change by tint; sent by the host)

| Token                                       | Use                                                  |
| ------------------------------------------- | ---------------------------------------------------- |
| `background`, `foreground`                  | Page and its text                                    |
| `card`, `card-foreground`                   | Cards                                                |
| `popover`, `popover-foreground`             | Menus, popovers                                      |
| `muted`                                     | Quiet backgrounds: chips, the secondary button, code |
| `muted-foreground`                          | Quiet text                                           |
| `hover`, `hover-foreground`                 | Hover and selected rows                              |
| `border`, `input`                           | Lines and field borders                              |
| `sidebar`, `sidebar-foreground`             | Sidebar surface and text                             |
| `sidebar-hover`, `sidebar-hover-foreground` | Hover and selected entries of the sidebar            |
| `sidebar-border`                            | Sidebar lines                                        |

## Fixed colours (never sent by a host)

`destructive`, `destructive-foreground`, `error`, `error-foreground`, `success`, `success-foreground`, `warning`,
`warning-foreground`, `chart-1` … `chart-5`.

Status colours are never used as brand accents and brand roles never as status (the `DESIGN.md` says why for Amber and
`warning`).

## Not colours (in the theme, not in the token lists)

`--spacing` (the unit), `--radius` and its steps, the type scale (`--text-xs` … and line heights), the monospace font,
`--spacing-header` where a layer user needs it, and the compact mode's rules below 768 px. The opt-out of the compact
mode is the class `haex-dense`.

## Mapping from the old names (migration aid for the later steps)

| Old (neutral meaning)                   | New                             |
| --------------------------------------- | ------------------------------- |
| `bg-secondary`                          | `bg-muted`                      |
| `text-secondary-foreground` (neutral)   | `text-foreground`               |
| `bg-accent`, `hover:bg-accent`          | `bg-hover`, `hover:bg-hover`    |
| `text-accent-foreground`                | `text-hover-foreground`         |
| `bg-sidebar-accent`                     | `bg-sidebar-hover`              |
| `text-sidebar-accent-foreground`        | `text-sidebar-hover-foreground` |
| `--brand-from`, `--brand-to` (gradient) | `--primary`, `--secondary`      |

A use of `secondary` that meant the brand (none exists today) keeps its name with the new meaning; the check's
migration mode (research R5) lists every use so that each is decided once.
