# Research: Controller mode, part 1

Measured on 2026-12-29 on Linux (WebKitGTK), with a virtual Xbox 360 gamepad created through `uinput`, in a hidden
display. Windows (WebView2) and macOS (WKWebView) are not measured.

## R1 — Who sees the gamepad

**Measured**: once a document has called `navigator.getGamepads()` and a button was pressed afterwards, the page and an
embedded frame both see the gamepad, whichever of them holds the keyboard focus. Before the first call, nothing is
reported; the first press after it makes the pad known.

With the installed haex-arcade extension in its sandboxed, cross-origin frame, the frame kept reading button A while
haex-vault's document held the focus, and also while the frame was `inert`, `visibility: hidden` or `display: none`.

**Consequences**:

- haex-vault can read the controller in its own document whenever it wants to; no focus handling is needed to _receive_
  input, and FR-005 (the extension has input again) holds for the controller without doing anything.
- FR-004 (nothing behind a dialog reacts) cannot be reached from outside the frame.

## R2 — Keeping an extension from reacting (FR-004)

**Decision**: haex-vault's frame shim (`src-tauri/src/extensions/protocol/shim.rs`), which already runs in every HTML
document of an extension before the extension's own scripts, wraps `navigator.getGamepads`. While haex-vault says a
controller dialog is open, the extension gets the same pads with every button released and every axis at rest. After the
dialog closes, this lasts until all buttons are released once.

**Rationale**: the only place that works (R1). Extensions need no change (FR-017). Pads stay "connected", so a game does
not report a lost controller. The release rule keeps the A that answered a prompt from arriving as a new press.

**Alternatives**: `inert`, hiding or focus moves (measured, no effect); removing the frame (loses its state); a new SDK
message (every extension would have to change).

**To verify early in the running app** (not measured): `Gamepad` objects of WebKit are live, so the wrapper returns copies,
and a capture-phase `gamepadconnected` listener of the shim keeps the live object of `event.gamepad` from the extension
while held. A test with a fake pad cannot show this.

**Limit**: this is not a security boundary. An extension can get an unwrapped `navigator` from a frame it creates itself.
It could read the controller, not answer haex-vault's prompts.

## R3 — Where haex-vault reads the controller

**Decision**: the web Gamepad API in haex-vault's own window, polled with `requestAnimationFrame` only while a dialog of
FR-009 is registered.

**Alternatives**: reading in Rust (for example `gilrs`): a new dependency and a second path beside the one extensions use,
without a benefit, since R1 shows the window can read at any time.

## R4 — Operating existing dialogs

**Decision**: haex-vault moves the DOM focus itself (nearest focusable element in the pressed direction inside the
topmost dialog or list) and activates with `click()`; for controls that open on a key (select, listbox) it dispatches the
keyboard event they listen for. B runs the dialog's own back action, which for a prompt is its non-granting answer.

**Rationale**: existing prompts stay as they are apart from one registration call each. Prompts that cannot be dismissed
(`dismissible=false`) ignore Escape, so "B = Escape" would not work.

**Alternatives**: synthetic Tab and Enter keys (browsers do not run default actions for them); controller handling inside
each control of `haex-ui` (spreads over a second repository).

## R5 — Is the dialog opened by controller?

haex-vault does not read the controller before the dialog exists (FR-001), so it cannot know which input opened it.
**Decision**: controller mode starts on when a button is held as the dialog appears; otherwise the first press switches it
on and does nothing else.

**Limit** (R1): if nothing read the pad before (no extension did), haex-vault cannot see a held button when its first
dialog opens. The pad then appears with its first press, which switches the mode on. A pad that appears with a button
down is treated as down at open.

## R6 — The folder dialog's round trip

**Decision**: keep the `FileDialogs` seam. Its production `pick_folder` asks haex-vault's window instead of the system,
the same way `extension_dialog_confirm` does (request event, one resolve command, ended event, dropped with the frame,
bounded wait). `DialogRequest` gains who asks. The answer is checked in Rust as today.

**Rationale**: `select_folder`, its checks and the tests that use `FakeDialogs` stay as they are.

The dialog is haex-vault's app-wide modal, not one drawn over the extension's tab: it grants access, so an extension must
not be able to draw something that looks like it, and small tabs would not hold a folder list.

## R7 — Remembering the last folder

**Decision**: a device-local table `extension_folder_choices_no_sync` in the vault database.

**Rationale**: paths must not reach other devices (constitution III); the window stores nothing in browser storage today;
spec 112 lists every device-local table, so the person can see and clear it.

## R8 — The hang seen with a real controller (FR-018)

Once, haex-vault's main thread ran in a loop (about 90 % CPU, high syscall rate) while it held a real Xbox 360 wireless
receiver; force-feedback events arrived on the device. It did not recur with that receiver, and the virtual pad (no force
feedback) did not show it. **Cause unknown.**

**Decision**: before release, a 30-minute soak test with the real receiver (quickstart §5) with a watcher that saves
stacks. If it happens again, it is diagnosed first. Reading in Rust would not avoid it: an extension that uses the
controller loads the web view's gamepad support anyway.
