# Feature Specification: Controller mode, part 1 — dialogs and folder choice

**Feature Branch**: `docs/131-controller-mode`

**Created**: 2026-12-29

**Status**: Draft

**Input**: User description: "controller mode for haex-vault, part 1 of 4 (foundation and folder picker): gamepad moves focus, A chooses, B goes back, hint bar and focus ring, switches on with the first gamepad press and off with mouse or keyboard; dialogs and permission prompts operable; haex-vault's own folder picker replaces the system dialog for extension folder selection"

## Overview

A person can use haex-vault from the sofa with a game controller. The whole controller mode comes in four parts, each usable on its own:

1. **This feature**: the basics, the dialogs and permission prompts that appear on their own or through an extension, and choosing a folder for an extension.
2. Launcher, windows and menus, including who receives the controller: haex-vault or an extension. Dialogs opened from there come with it.
3. Unlocking the vault. The on-screen keyboard for text fields came earlier than planned, with `@haex-space/ui`; it opens in every dialog this feature covers.
4. The single views (files, passwords, chat, settings), especially where right-click or drag and drop is needed today.

Controller mode is the same interface as with mouse and keyboard, not a second one.

The reason to start here: an extension that is played or operated by controller opens the system's folder dialog, and that dialog cannot be operated or closed by controller. The person is stuck until they take the mouse.

## Clarifications

### Session 2026-12-29

- Q: Which dialogs must part 1 make operable by controller? → A: Only those that appear on their own or through an extension (permission prompts, agent and browser bridge prompts, invitations, model replacement, notices, storage credentials) and the folder dialog; the others come with the parts that make their views reachable.
- Q: How is a prompt kept from being answered by accident? → A: A and B act only after the prompt has been visible for half a second; the directions act at once.
- Q: Where does the folder dialog start when the extension names no folder? → A: In the folder last taken for this extension on this device; the first time in the overview of places and drives.

### Session 2027-01-01

- Q: May menus differ in what the buttons mean? → A: No. There is exactly one scheme everywhere, and the person can configure it. Buttons in a running game stay separate, per game.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Choose a folder for an extension by controller (Priority: P1)

A person operates an extension with a controller and chooses "choose folder". haex-vault shows its own folder dialog. The person moves through the places, drives and folders with the direction pad, opens folders with A, goes up with B, takes the open folder, and is back in the extension, all without mouse or keyboard.

**Why this priority**: It removes the dead end that exists today and is useful without any other part of controller mode.

**Independent Test**: In an extension that asks for a folder, choose a folder two levels below the home folder using only a controller, and see that the extension lists its content.

**Acceptance Scenarios**:

1. **Given** an extension asks for a folder, **When** the dialog opens, **Then** it is haex-vault's own dialog, names the asking extension and the access it gets (reading this folder), and one entry is visibly selected
2. **Given** the folder dialog is open, **When** the person presses a direction, **Then** the selection moves to the next entry or button in that direction and stays visible
3. **Given** a folder is selected, **When** the person presses A, **Then** its subfolders are shown
4. **Given** an open folder below the starting places, **When** the person presses B, **Then** the parent is shown with the folder just left selected; this holds up to the place or drive the folder lies in, and above that comes the overview
5. **Given** an open folder, **When** the person takes it, **Then** the dialog closes, the extension can read exactly that folder and what lies in it, and the extension has the controller again
6. **Given** the dialog is at the starting places, **When** the person presses B, **Then** it closes and the extension learns that nothing was chosen
7. **Given** the same dialog, **When** the person uses mouse or keyboard instead, **Then** every one of these actions works as well
8. **Given** the extension names a title or a folder to start in, **When** the dialog opens, **Then** it shows the title and starts in that folder
9. **Given** the person has taken a folder for this extension on this device before and the extension names no start folder, **When** the dialog opens, **Then** it starts in that folder

---

### User Story 2 - Answer dialogs and permission prompts by controller (Priority: P2)

While the person uses the controller, haex-vault asks something: a permission prompt, a confirmation, a notice. The person reads it, moves between the answers, answers or dismisses it, and continues.

**Why this priority**: Without it the next question from haex-vault is again a dead end. It comes after P1 because no prompt appears in the folder choice itself.

**Independent Test**: Trigger a permission prompt from an extension and answer it once with "allow" and once with "deny" using only the controller.

**Acceptance Scenarios**:

1. **Given** a permission prompt appears, **When** it opens, **Then** the selection is on an answer that grants nothing
2. **Given** the person holds or is pressing A while a prompt appears, **When** the prompt is shown, **Then** that press answers nothing; only a press of A or B that begins after the prompt has been visible for half a second counts
3. **Given** a dialog with several controls, lists or drop-downs, **When** the person uses directions, A and B, **Then** every control can be reached and operated
4. **Given** a dialog that needs text to be completed, **When** the person uses only the controller, **Then** A on the text field opens an on-screen keyboard, B closes that keyboard and leaves the selection on the field, and B again closes the dialog
5. **Given** a haex-vault dialog is open over an extension, **When** the person uses the controller, **Then** only the dialog reacts

---

### User Story 3 - The mode switches by itself and explains itself (Priority: P3)

Nobody turns controller mode on in the settings. With the first button press it shows a focus frame and a hint bar; with mouse or keyboard both disappear.

**Why this priority**: The first two stories work with a plain selection; this makes the mode discoverable and keeps it out of the way otherwise.

**Independent Test**: Open a dialog, press a button on the controller, then move and click the mouse; watch frame and hints appear and disappear.

**Acceptance Scenarios**:

1. **Given** a dialog is open and was operated by mouse, **When** the person presses a controller button, **Then** the focus frame and the hint bar appear, and this first press changes nothing else
2. **Given** controller mode is on, **When** the person clicks or types, **Then** frame and hints disappear and nothing else changes
3. **Given** controller mode is on, **When** the hint bar is shown, **Then** it names what A, B and the directions do here, with symbols matching the controller's buttons
4. **Given** no controller is used, **When** the person works with haex-vault, **Then** nothing looks or behaves differently from today, apart from the folder dialog of extensions

### Edge Cases

- The controller is switched off or unplugged while a dialog is open: the dialog stays as it is, controller mode ends, nothing is chosen.
- A direction is held: the selection repeats after a short delay and stops at once on release.
- Two controllers: either operates the dialog.
- A folder cannot be read (no permission, drive removed): the dialog says so and the person can go back.
- The remembered or named start folder no longer exists or is protected: the dialog starts at the overview of places and drives.
- The person chooses a protected folder: it is refused as today and the person can choose another.
- A folder with thousands of subfolders: moving through it stays smooth, and page-wise jumping is possible.
- The extension is closed, the vault is locked or the request times out while the folder dialog is open: the dialog closes and nothing is granted.
- A second request arrives while the folder dialog is open: it is shown after the first is answered, and FR-003 applies to it anew.
- The extension runs in its own window: the dialog appears in the window the person is looking at.
- A controller that the system does not report in the standard layout: in this part it does not operate haex-vault.

## Requirements _(mandatory)_

### Functional Requirements

**Controller basics**

- **FR-001**: haex-vault MUST read controllers only while one of the dialogs or prompts of FR-009 is open; outside of them a controller press MUST change nothing in haex-vault in this part.
- **FR-002**: Direction pad and left stick MUST move the selection; A MUST activate the selection; B MUST go back one level and, at the top level, dismiss the dialog with its non-granting answer.
- **FR-003**: A press or held direction that began before a dialog appeared MUST have no effect on it. A and B MUST additionally have no effect during the first half second a dialog is visible; the directions act at once.
- **FR-004**: While a haex-vault dialog is open, controller input MUST NOT act on anything behind it, including the extension that was in use.
- **FR-005**: After the dialog closes, the extension or view used before MUST have input again without a mouse click.
- **FR-019**: There MUST be exactly one controller scheme. Confirm, back, paging and the menu of a running game mean the same button in every dialog, list and menu of haex-vault and of every extension; back never accepts anything, and the on-screen keyboard opens with confirm only.
- **FR-020**: The person MUST be able to set the scheme in haex-vault's settings by choosing an action and pressing the button for it, and to restore the defaults. It applies at once, also in open extensions, and stays on this device. The hints MUST show the buttons as set.
- **FR-006**: Controller mode MUST switch on with the first controller press and off with mouse, touch or keyboard use, without a setting to turn it on.
- **FR-007**: In controller mode the selection MUST be marked clearly enough to see from two metres away, and a hint bar MUST name the available actions.
- **FR-008**: Hints and new texts MUST exist in every language haex-vault offers.

**Dialogs and prompts**

- **FR-009**: Every dialog that appears on its own or through an extension (permission prompts, agent and browser bridge prompts, invitations, model replacement, notices, storage credentials, the folder dialog, the choice of an encrypted folder, the confirmations for sharing a file, a sync rule or a contact, linking a mail address, and the question before closing), and every dialog opened from one of these, MUST be answerable or dismissable by controller; every control except text fields MUST be reachable. Dialogs a person opens from haex-vault's own views are not part of this, and neither are the question about the local network and the first-start pages: both appear right after the person unlocked or set up the vault with keyboard or mouse (part 3).
- **FR-010**: A permission prompt MUST open with the selection on a non-granting answer. The folder dialog MUST NOT open with the selection on taking or creating a folder.

**Folder choice for extensions**

- **FR-011**: When an extension asks for a folder on a computer, to read it or to save files into it, haex-vault MUST show its own folder dialog instead of the system's, for mouse and keyboard users as well.
- **FR-012**: The dialog MUST reach the person's usual places, all mounted drives and every folder below them that the person's account can read, linked folders included. haex-vault's own folders and encrypted folders are not listed. A folder that holds haex-vault's own data (for example the home folder, when reading is asked) is refused inside the dialog, which stays open.
- **FR-013**: Looking through folders MUST grant the extension nothing and tell it nothing; only the taken folder is handed to it, with the same access as today.
- **FR-014**: Folders haex-vault protects today MUST stay refused.
- **FR-015**: The dialog MUST name the asking extension and what it gets (reading the folder, or saving a given number of files into it), and MUST honour the title and start folder the extension gives. Without a start folder from the extension it MUST start in the folder last taken for this extension on this device, the first time at the overview of places and drives. The remembered folder stays on this device and grants nothing by itself.
- **FR-016**: The person MUST be able to create a folder in the open folder with mouse, keyboard and controller.
- **FR-017**: Extensions MUST NOT need any change to get the new dialog.

**Stability**

- **FR-018**: A connected controller MUST NOT make haex-vault slow or unresponsive, whether it is used or idle.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: A person chooses a folder two levels below their home folder with a controller alone in under 30 seconds, without instructions.
- **SC-002**: Every dialog named in FR-009 can be left by controller: zero dead ends in a walk through all of them.
- **SC-003**: In 20 prompts that appear while A is being pressed repeatedly, none is answered by a press that began within half a second of its appearance or earlier.
- **SC-004**: With a controller connected and in use for 30 minutes, haex-vault stays responsive throughout.
- **SC-005**: A person choosing a folder with the mouse needs no more clicks than with the system dialog for a folder directly in their usual places.

## Assumptions

- Computers only (Linux, Windows, macOS). Phones and tablets have no folder choice for extensions today and are not part of this.
- The system's dialogs for opening and saving single files stay as they are; they cannot be operated by controller. They are taken up in part 4.
- The system dialog also offers typing a path and browsing network locations. haex-vault's dialog does not; network folders mounted by the system appear as drives or folders.
- Hidden folders are not listed by default and can be switched on.
- The person unlocks the vault with keyboard or mouse; controller unlocking is part 3.
- haex-vault's existing folder list for sync rules is the starting point for the new dialog.

## Dependencies and Risks

- On 2026-12-29 the test app once stopped responding while it held a connected controller: its main thread ran in a loop. The cause is not known and the controller is not proven to be involved. Planning MUST include finding out, since this feature makes haex-vault itself read the controller.
- Whether haex-vault receives controller input while an extension had the focus, and whether an extension can be kept from reacting to it, depends on the system's web view and needs to be tried early.
