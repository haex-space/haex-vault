# Quickstart: verify the layer by hand

Run from a haextension checkout on the stage's branch. `P` is `packages/haex-ui`.

## 1. A sample app matches haex-vault (story 1)

1. Take one extension (`apps/haex-notes`), remove its own `--primary` lines from `app/assets/css/tailwind.css` and
   its colour classes it does not need, and start it.
2. Open the same screen kinds in haex-vault (holzi) and in the extension: a button, a field, a card, a menu, the
   sidebar. Compare the light and the dark scheme, then below 768 px.
3. Expected: palette, spacing, radius, type scale and touch sizes are the same; only the content differs.
4. With no override the primary is Sky, the secondary Fuchsia, the tertiary Amber (the defaults of the layer).

## 2. Roles follow a runtime change (story 2)

1. In the sample app's browser console run
   `document.documentElement.style.setProperty('--primary', 'oklch(0.7 0.2 150)')`, then the same for
   `--secondary` and `--tertiary`.
2. Expected: every use of the role changes in the same frame.
3. Hover a list row, select a row, look at a chip and the secondary button.
4. Expected: they stay neutral at any role value.

## 3. The old neutral meaning is gone from the layer

Run `pnpm check:design` in `P` with `"migration": true`. Expected: no finding in `P/components`. Then set
`"migration": false`; the layer's check stays green.

## 4. The plugin (story 3)

1. Unit: `node --test P/tests/tokens.test.ts` (map in, variables out; unknown name dropped; invalid value dropped;
   changed map removes omitted names; empty map removes all).
2. In the sample app, in a host that sends no map: the defaults show, no error in the console.
3. A host that sends the map arrives with step 2 of the design; until then the plugin has nothing to apply, and the
   unit test of step 1 is the proof of its behaviour.

## 5. The check finds what it must (story 5)

1. In a scratch copy add to a component: `class="bg-blue-500"`, a style `color: #0ea5e9`, `class="text-[red]"`.
2. Run `pnpm check:design`. Expected: three findings with file and line, exit code 1.
3. Add an `exceptions` entry for the file with a reason; run again. Expected: no finding for them, exit code 0.
4. Remove the reason from the entry. Expected: an `exception` finding, exit code 1. Remove the violations but keep the
   entry. Expected: an `exception` finding that it silences nothing.

## 6. `DESIGN.md` (story 4)

Read `P/DESIGN.md`. Expected: you can tell which token is for a main action, which for a hover row, which for a hint,
and how an exception is declared, without opening a CSS file; and a search of the document for a colour or a size
value of the theme finds none.
