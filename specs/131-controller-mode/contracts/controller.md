# Contract: controller operation

## One scheme

There is one controller scheme for haex-vault's dialogs and every extension. The person sets it in "General → Controller";
it is a device preference (`controller.scheme`), because the button numbers depend on the system. `@haex-space/ui` holds it
(`lib/controller/scheme.ts`) and carries it out (`composables/useController.ts`), here and in the extensions. Nobody else
gives a button a meaning in a menu, a list or a dialog. What buttons do in a running game is the game's own matter.

| Action     | Default | May be assigned                                    |
| ---------- | ------- | -------------------------------------------------- |
| `confirm`  | A (0)   | face and shoulder buttons, triggers, Start, sticks |
| `back`     | B (1)   | the same                                           |
| `pageUp`   | LB (4)  | the same                                           |
| `pageDown` | RB (5)  | the same                                           |
| `menu`     | B (1)   | the same except LB, RB, Start; pressed with Select |

A button in use changes places with the old one. `menu` may share its button, since Select is held with it. A stored or
sent scheme in which two of the other actions share a button counts as none.

## Buttons (standard mapping, default scheme)

| Input             | Effect                                             |
| ----------------- | -------------------------------------------------- |
| D-pad, left stick | move the focus; repeats after 400 ms, every 120 ms |
| A (0)             | activate the focused control                       |
| B (1)             | close an open list; else the dialog's back action  |
| LB / RB (4, 5)    | a page up / down in a list                         |

- A press or direction already down when a dialog appears has no effect on it.
- A and B have no effect in the first 500 ms a dialog is visible.
- A pad without the standard mapping is ignored.

## A dialog taking part

`useController({ root, open, key, back })`; the control that starts focused carries `data-controller-initial` (for a
prompt: a non-granting one; in the folder dialog never take or create). A dialog counts only while `open` is true and it
is visible (not in a hidden workspace or tab). A change of `key` (the next question in the same component) starts over:
lock, held buttons, focus. Nested dialogs and open lists are found in the DOM; the topmost one is operated.

## Host → extension frame

Over the shim's channel (`shimChannel.post`, not the SDK port): `{ type: 'controller', held: boolean, scheme }`, sent on change and
on every `hello` of the shim (also when not `fresh`).
While `held`, and afterwards until all buttons are up, the shim's `navigator.getGamepads` reports every button as not
pressed and every axis as 0. A new document of the extension's own frame counts as held until the first message arrives. A frame nested in it
(development pages only) gets the state from the frame around it and asks for it when it loads. The pad of a connection event
reports the same, read anew each time.

The shim puts `scheme` on the page as `window.haexController.scheme` and dispatches `haexcontrollerchange` on the window; a
message without `scheme` changes nothing.

## Hint bar

Shown only in controller mode: directions, A, B with what they do, symbols by the pad's maker (Xbox, PlayStation,
Nintendo; else Xbox).

## Text fields

`confirm` on a text field opens the on-screen keyboard of `@haex-space/ui`; no other button does. Its Done key keeps the
text, `back` takes it back. The
keyboard is a dialog of its own on top, whose keys take the offered moves (`data-controller-virtual`). When it closes, the
focus stays where it was in the dialog below; so it does after an open list.
