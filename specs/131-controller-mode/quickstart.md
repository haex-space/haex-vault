# Quickstart: Controller mode, part 1

Needs: a computer, a game controller, an extension that asks for a folder (haex-arcade: "choose folder").

1. **Folder by controller** (SC-001): a person who got no instructions opens the extension, chooses "choose folder" and takes a folder two levels below the home folder with the controller alone, in under 30 seconds. The extension lists it. Then choose again, go up once with B and take that folder.
2. **Again**: choose again; the dialog starts in that folder.
3. **Mouse**: the same with the mouse, and create a folder.
4. **Prompts** (SC-002, SC-003): trigger 20 permission prompts while pressing A repeatedly; no press that began before a prompt appeared or within its first half second answers it (a later press may). Deny, trigger again, allow. Repeat the two cases for each dialog of FR-009. While a prompt is open over a game, the game does not move.
5. **Soak** (SC-004, research R8): play for 30 minutes with the real controller, open dialogs now and then, watch CPU. On a
   hang, save the stacks of the main thread before closing.
6. **Unplug** while a dialog is open: it stays, nothing is chosen.
7. Windows and macOS: steps 1, 4 and 6 (not measured in research).
