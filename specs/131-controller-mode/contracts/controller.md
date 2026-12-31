# Contract: controller operation

## Buttons (standard mapping)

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

`useControllerDialog({ root, open, key, back })`; the control that starts focused carries `data-controller-initial` (for a
prompt: a non-granting one; in the folder dialog never take or create). A dialog counts only while `open` is true and it
is visible (not in a hidden workspace or tab). A change of `key` (the next question in the same component) starts over:
lock, held buttons, focus. Nested dialogs and open lists are found in the DOM; the topmost one is operated.

## Host → extension frame

Over the shim's channel (`shimChannel.post`, not the SDK port): `{ type: 'controller', held: boolean }`, sent on change and
on every `hello` of the shim (also when not `fresh`).
While `held`, and afterwards until all buttons are up, the shim's `navigator.getGamepads` reports every button as not
pressed and every axis as 0. A new document of the extension's own frame counts as held until the first message arrives. A frame nested in it
(development pages only) gets the state from the frame around it and asks for it when it loads. The pad of a connection event
reports the same, read anew each time.

## Hint bar

Shown only in controller mode: directions, A, B with what they do, symbols by the pad's maker (Xbox, PlayStation,
Nintendo; else Xbox).

## Text fields

A clicks the focused field, and `@haex-space/ui` opens its on-screen keyboard for a click made by a controller. The
keyboard is a dialog of its own on top, whose keys take the offered moves (`data-controller-virtual`). When it closes, the
focus stays where it was in the dialog below; so it does after an open list.
