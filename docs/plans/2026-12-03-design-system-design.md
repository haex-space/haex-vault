# Design system for haex-vault and the haextensions

**Status**: Design agreed with the operator on 2026-12-03; not yet specified or planned.
Builds on the incremental alignment with haex-vault 2.x's look (#299 colours, #302 spacing,
#303 sidebar) and on the appearance settings of
[`specs/035-appearance-and-fields/`](../../specs/035-appearance-and-fields/).

## Goal

haex-vault and every haextension of ours look like one product. The look comes from one set of
tokens in one place, the user can still change the colours at runtime, and a check finds
deviations.

## Decisions

| #   | Question                                             | Decision                                                                                                                                                                                                        |
| --- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Where does the system live?                          | In the haex-ui Nuxt layer (`haextension/packages/haex-ui`): tokens in `theme.css`, rules in a `DESIGN.md`, plus the plugin that applies the host's values. haex-vault and the extensions inherit it.            |
| 2   | What do we take from Open Design?                    | Nothing as a dependency, no spaex atom for now. Only the nine-section shape of a `DESIGN.md` is borrowed. A spaex atom (a short pointer "read `DESIGN.md` before UI changes") comes later, if it proves useful. |
| 3   | Scope of the first step?                             | Tokens in haex-ui, `DESIGN.md`, and an automatic check (`pnpm check:design`).                                                                                                                                   |
| 4   | Brand colour roles?                                  | Three: `primary`, `secondary`, `tertiary`, each with a `-foreground` chosen by contrast. All three are user-changeable in the appearance settings.                                                              |
| 5   | Names of the roles?                                  | The shadcn names. The neutral tokens that used them are renamed (below), in one pass across haex-ui, haex-vault and all extensions of ours.                                                                     |
| 6   | Default colours?                                     | Primary Sky (hue 237, as now), Secondary Fuchsia (as haex-vault 2.x and the wordmark gradient), Tertiary gold (Amber measured too close to `warning`).                                                          |
| 7   | What does an extension receive?                      | Token names and their current values, next to `theme` and `locale`. Whether it uses them is its own business; the SDK applies nothing.                                                                          |
| 8   | Who must follow the system?                          | Our own extensions, via the haex-ui plugin and the check. Third-party extensions are not checked.                                                                                                               |
| 9   | Per-app accent colours (notes violet, mail teal, …)? | Dropped for our tool extensions. Games (tetris, unicorn, …) keep their colours as a documented exception.                                                                                                       |
| 10  | Backward compatibility?                              | None: haex-vault has no users yet. Old names are replaced, not aliased.                                                                                                                                         |

## Colour roles and tokens

Brand roles (the colours of the user's choice):

| Role      | Token         | Use                                                      |
| --------- | ------------- | -------------------------------------------------------- |
| Primary   | `--primary`   | Main actions, active selection, focus ring, links        |
| Secondary | `--secondary` | Second emphasis: secondary actions, badges, gradient end |
| Tertiary  | `--tertiary`  | Third emphasis: hints, charts, rare accents              |

Each has a `-foreground`. The tertiary is warm like `--warning`: the check and `DESIGN.md` keep the two
roles apart (status colours are never used as a brand accent and the other way round).

Neutral tokens. The shadcn `--secondary` and `--accent` were neutral surfaces. In the defaults
`--secondary`, `--muted` and `--accent` hold the same value (`oklch(0.97 0.006 240)`) and the
"component" tint sets them together, so nothing new is invented:

| Before                                          | After             |
| ----------------------------------------------- | ----------------- |
| neutral `--secondary` (chips, secondary button) | `--muted`         |
| neutral `--accent` (hover, selected row)        | `--hover`         |
| `--sidebar-accent`                              | `--sidebar-hover` |

`--border`, `--input`, `--card`, `--popover`, `--background`, `--foreground` stay. The existing
`--brand-from` / `--brand-to` (wordmark gradient) are replaced by `--primary` and `--secondary`.

Risk: `bg-secondary` stays a valid class but changes its meaning, so a missed place turns
coloured instead of failing. Therefore the rename happens in one pass in every repo, the pins move
together, and the check looks for classes of the old meaning until the migration is done.

## Runtime changes

Unchanged mechanism: `useAppearance` sets the token values on `<html>` with `setProperty`, an
inline style beats the defaults of the theme, and Tailwind's `@theme inline` makes the utilities
read the variables in the browser. A change applies at once, without a build.

What the roles add:

- `TOKEN_CONTROL` in `src/lib/appearance/tokens.ts` gets `secondary`, `secondary-foreground`,
  `tertiary`, `tertiary-foreground`, and the renamed `hover` tokens (control `component`).
- `Appearance` gets the controls `secondary` and `tertiary` (seven instead of five); the control
  now called `accent` is renamed `primary`. `DEFAULT_APPEARANCE` and the presets get the defaults
  of decision 6.
- `@theme inline` maps `--color-secondary`, `--color-tertiary` and `--color-hover`.
- No token appears as a fixed value in a class or stylesheet (`bg-[#0ea5e9]`), otherwise a
  runtime change would miss it. The check enforces this.

## Delivery to the extensions

Finding: an extension is a sandboxed iframe (`sandbox="allow-scripts allow-pointer-lock"`) with
its own document, so the variables on the host's `<html>` do not reach it. The host reports only
`theme` and `locale` (`extension_host_context_set` in `useExtensionHost.ts`), the SDK hands them
over as `ApplicationContext` and fires `haextension:context:changed`. The colours never arrive;
each extension hard-codes its own `--primary`.

Design:

1. The host derives (contrast guarantees and tints stay in `derive.ts`, once) and sends the
   resulting map for the current scheme, `{ "--primary": "oklch(…)", … }`, in the context.
2. `vault-sdk`: `ApplicationContext` gets a `tokens` field. It only carries the data; the SDK
   applies nothing, so any extension may ignore it.
3. The haex-ui plugin applies the map to its own `<html>` at start and on every
   `context:changed`. Only our extensions load it (`extends: haex-ui`).
4. The defaults in haex-ui equal the default appearance, so there is no colour jump before the
   first context arrives.

Both runtime modes (`iframe` and native `webview`) read the same context; the webview mode was
not tested.

## Tokens beyond colour

Moved from holzi's `src/assets/css/tailwind.css` into the haex-ui theme, so the extensions inherit
them:

- `--spacing: 0.275rem`, `--radius: 0.625rem` and the derived radii;
- the type scale (holzi's chat-markdown headings and monospace stack style only holzi's own content and stay there);
- the compact mode below 768 px: larger type steps, buttons and fields of 44/48 px, with the
  opt-out class for dense places.

`DESIGN.md` in haex-ui, nine sections after the Open Design shape: atmosphere, colour roles,
typography, components, layout, depth, do/don't, responsive behaviour, agent guide. It names tokens
and never repeats values that live in the CSS, so it cannot drift from them.

## Check

`pnpm check:design` in holzi and in haextension; exceptions go into a list with a reason each:

- no colour literals (`#…`, `rgb()`, `hsl()`, `oklch()`) in `.vue`, `.ts` and CSS outside the theme;
- no Tailwind palette colours (`bg-blue-500`) and no arbitrary colour values (`bg-[#…]`);
- a test that every token the host sends exists in the theme (and the other way round);
- until the migration is done: classes of the old meaning (`-accent`, neutral `-secondary`).

The check runs as a plain script like the other `check:*` scripts, so it must not pull DOM
globals into the node sandbox; run all of them after a change.

## Rollout

Because of the pins in four steps:

1. **haex-ui**: theme (roles, rename, spacing, radius, type, compact mode), `DESIGN.md`, the apply
   plugin, the check script.
2. **vault-sdk and host**: `tokens` in the context (Rust context struct and `extension_host_context_set`,
   `ApplicationContext`).
3. **holzi**: new pin, local overrides of `tailwind.css` removed, rename, seven appearance
   controls, send the tokens. _Step 3a (pin, stylesheet, neutral rename, `check:design`) is done in spec 115; the
   seven controls (3b) are done in spec 116: primary, secondary and tertiary, appearance version 2, `migration` off._
4. **Extensions** (in parallel to 3): fixed `--primary` removed, rename, plugin active, check
   green. _Done in haextension (spec 024, pull requests #217 to #236): findings 859 to 0 (850 after
   haex-files was removed from the repository), 45 content exceptions, each with a path narrower than
   an app and a reason. The four games keep their own palette and fixed `--primary` as a documented
   exception; haex-pass-browser takes the layer's static default colours (no live vault colours); the
   per-app SDK overrides and the global pin at 5.4.2 are gone. Not checked yet: a look at the
   migrated apps inside a running vault._

Steps 1 and 2 are independent. 3 and 4 start when both are released.

## Open points

- The equality of neutral `secondary`/`muted`/`accent` holds in the light and the dark defaults
  (read in `tailwind.css`, and `muted` equals `hover` in the layer's theme, tested in step 1). Still
  to verify in the holzi step: the tints of the "component" control before the rename.
- Native `webview` mode of extensions: does the context reach it unchanged?
- Which extension files with colour literals are legitimate (games, drawing, image editing) and go
  into the exception list (decided in spec 024: content colours stay as narrow exceptions, see step 4). Baseline of step 1 (`apps/**`, migration mode, no exceptions, 740 files,
  0.9 s): 851 findings, namely `old-neutral` 276 in 56 files, `colour-literal` 512 in 88 files,
  `palette-class` 63 in 18 files, `arbitrary-colour` 0. Per app: haex-notes 175, haex-draw 148,
  haex-pass-browser 130, haex-code 130, haex-doom 112, haex-mail 53, haex-image 37, haex-tetris 23,
  haex-calendar 22, haex-puzzle 9, haex-files 9, haex-game-unicorn 3.
- Whether a spaex atom ("read `DESIGN.md` before UI changes") pays off, once `DESIGN.md` exists.
