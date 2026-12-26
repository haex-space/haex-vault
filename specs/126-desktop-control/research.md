# Research: Desktop control for agents

Date: 2026-12-22. Versions and platform tables were read on this day from crates.io and the projects' READMEs. Only R5 was
run, on 2026-12-25.

## R1: What Tauri brings

There is no official Tauri plugin for reading the screen or for mouse and keyboard input.

| Candidate                                  | State                                                               | Verdict                                         |
| ------------------------------------------ | ------------------------------------------------------------------- | ----------------------------------------------- |
| `tauri-plugin-global-shortcut` (official)  | Windows, macOS, Linux X11; its base `global-hotkey` says "X11 Only" | use for the stop shortcut there                 |
| `tauri-plugin-screenshots` 2.2.0           | community, last release 2025-05                                     | no: a wrapper, use the capture library directly |
| `tauri-plugin-user-input` 0.1.1            | community, about 100 downloads in 90 days                           | no                                              |
| `tauri-plugin-macos-permissions` 2.4.0     | community, released 2026-12-21, widely used                         | candidate for FR-023                            |
| `tauri-plugin-android-accessibility` 0.2.2 | community, 5 downloads in 90 days                                   | no; as reference at most                        |

**Decision**: use Tauri for what it is good at (windows, permissions, the plugin mechanism with Kotlin on Android, which
`src-tauri/plugins/haex-android` already uses) and build one own plugin over an own library:

```text
haex-desktop-control        Rust library: abilities, session, picture, element list, input, stop
tauri-plugin-haex-desktop   thin Tauri plugin: permissions, commands
haex-vault                  native executor in the action catalog, right, approvals, UI
```

A pure Tauri plugin was rejected: programs without Tauri could not use it (FR-025).

## R2: Libraries under it

- **Picture**: `xcap` 0.11.0 (Windows, macOS, X11; Wayland "not fully supported in some special scenarios", through the
  portal where the desktop is neither GNOME nor KDE).
- **Input**: `enigo` 0.6.1 (Windows, macOS, X11 stable; Wayland experimental). Its portal backend does **not** implement
  absolute pointer motion (`KNOWN_ISSUES.md`), so it cannot click at a position of a picture. Its choice of the Linux backend
  is made at compile time.
- **Wayland**: therefore the portal directly, through `ashpd` 0.14.3: one session of `RemoteDesktop` with `ScreenCast`, whose
  absolute positions refer to the shared stream. Pictures come over PipeWire; `pipewire` would be a new native dependency in
  the devShell and the packages.
- **Windows** (changed on 2026-12-25): neither `xcap` nor `enigo`. `enigo` does not reach a second screen, and the mouse hook,
  the lock and the rights of a window need direct calls anyway, so the official `windows` crate does all of it.
- **Element list**: `atspi` 0.30.0 (Linux), UI Automation through the official `windows` crate (Windows, changed on 2026-12-26:
  `uiautomation` 0.26.0 brings an older `windows` crate along), the system's accessibility interface (macOS). No maintained
  library covering all three was found.

## R3: open-skydive as a template

<https://github.com/Anil-matcha/open-skydive>, MIT. Python planner, Swift client for macOS, Rust clients for Windows and Linux
(about 12,000 lines). Worth taking over as ideas: pictures only on change, several steps per answer, releasing held keys on
stop, refusing drive mode without a working stop. Not taken over: planner, providers, safety gate, voice, MCP server, because
haex-vault has them. Code taken over needs its MIT notice. Its README says that the Wayland path has not yet run on a real
GNOME desktop.

## R4: Where it hooks into haex-vault

- Definitions: a new `src/lib/actions/desktopActions.ts` with `runner: 'native'` (ADR 0011), as `browserActions.ts`.
- Execution: a `NativeExecutor` (`src-tauri/src/chat/tools/native_action.rs`) with `serves_external_agents`.
- Right: a scope in `src/lib/actions/scopes.ts` and a rights group beside `src-tauri/src/mcp_server/grants/browser.rs`.
- Pictures: `ToolImage` exists; `NEED_IMAGES` in `src-tauri/src/chat/turn/images.rs` hides picture tools from models without
  pictures.
- **Gap**: `native_result` in `src-tauri/src/mcp_server/results.rs` passes on `reply.result` and drops `reply.images`, so
  external and subscription agents get text only. FR-008 closes it, for the browser's screenshot too.
- Numbered marks, positions tied to the picture shown, and "the user takes over" exist for the browser
  (`agent_browser/marks.rs`, `view.rs`, `session_pause.rs`, `takeover.rs`). The plan decides what is shared.

## R5: Feasibility test on COSMIC (run on 2026-12-25)

Read from the operator's machine (COSMIC 1.12.0, Wayland): `RemoteDesktop` version 2 with keyboard, pointer and touch;
`ScreenCast` version 4 with all cursor modes; no `GlobalShortcuts` and no `InputCapture`. So a program can neither register a
stop shortcut nor watch the keyboard there.

The throwaway test must answer:

1. Does an absolute click land where the picture shows it, also with scaling and two screens?
2. Does text with umlauts arrive correctly?
3. Can the user's own movement be told apart, by comparing the pointer position in the stream's cursor metadata with the
   position last sent? How late and how often wrong?
4. Does the permission survive a restart (restore token)?
5. Can a small stop window stay on top of other programs?
6. Can HaexVault's own windows be recognised in the picture? Wayland does not tell a program where its windows
   are. The lock of FR-016 does not depend on it (R7).

### Result (2026-12-25)

COSMIC 1.12.0, one screen of 2560 × 1600 at 150 %, German keyboard layout. A throwaway program used one `RemoteDesktop`
session with `ScreenCast`, read the pictures through PipeWire, found coloured marks in them and operated only its own
fullscreen window. Two runs; no picture was stored. **Desktop control is feasible on COSMIC through the portal.**

1. **Click: yes, except the first of a session.** 13 of 15 clicks landed exactly on the mark (0 px off), in the corners too.
   The two misses were the first click of each run: it landed where the pointer had been before, about 1000 px away. The
   positions are pixels of the picture; the scaling needs no conversion. Two screens were not tested.
2. **Text: yes.** Umlauts, `ß`, `€`, brackets, and characters the layout does not have (`Łódź я 😀`) arrived complete through
   key symbols.
3. **The user's own movement: yes, while the agent rests.** The stream reports the pointer as metadata. All 60 single moves
   came back (median 18 ms, slowest 40 ms). Among the 203 reports during 250 quick moves none was wrongly taken for the user.
   A movement of the user was noticed 7 ms after the window under the pointer got it (one measurement). Noticing it while
   the agent moves the pointer at the same time is not proven: the test counted a leftover position as the user's.
4. **Permission after a restart: no.** The portal returned no restore token although the program asked for a lasting
   permission. The user has to allow every session in COSMIC's dialog.
5. **Stop window: yes, as a layer surface.** `zwlr_layer_shell_v1` in the layer `overlay` stayed above a fullscreen window,
   was visible in the picture, and took a click that did not reach the window below. A normal window cannot do this.
6. **Own windows in the picture: not settled.** Marks of a known colour were found reliably. COSMIC also offers
   `zcosmic_toplevel_info_v1`, which was not tried.

What follows for the plan:

- Before every click, wait until the reported pointer position is the wanted one, and move again if it is not. That
  covers the lost first move, which would otherwise click something the user did not mean.
- A session starts with the system's dialog, which has to be answered by hand (or by an assistive tool). Control by voice alone
  therefore needs a session that lasts as long as the vault is open, or another way in on COSMIC.
- Detecting the user during the agent's own movement needs a further measurement.
- `pipewire` and a layer-shell library are needed on Linux.

### Second result: the library (2026-12-25)

COSMIC 1.12 in a virtual machine, one screen of 1280 × 800, `device_check` with its stress part, on the last state of the
library's second pull request.

- **Clicks**: 100 of 100 on the mark, at most 1 px off, about 100 ms each. Right and double click, drag and scroll arrived.
- **Text**: 1000 and 15,000 characters arrived complete and in order.
- **Stop**: in 100 stops during a long text the last key reached the window at most 52 ms later (58 and 78 ms in earlier runs),
  well below the 500 ms of the gate (R13).
- **The user's own movement**: noticed 13 to 50 ms after the window got it while the agent rests, and in 3 of 3 rounds while the
  agent moved the pointer at the same time. In no run was the agent's movement taken for the user's.
- **Lock**: locking the screen ends the session. COSMIC tells it by the signal of `login1` only; `LockedHint` stays "no". While
  the screen is locked, the system's question cannot be answered.
- **Typing can bring a desktop down.** The first check sent every character as a portal call and crashed the operator's desktop:
  open files piled up between its programs until the limit of the user was reached. The direct way (R11) avoids that for the
  portal, but every piece of text still makes Xwayland load two keyboard tables. With 50 ms between the pieces up to 300 files
  waited, and more came; with 100 characters every 250 ms at most 2.
- **Not tested**: two screens, other desktops than COSMIC, and a lock while a session is kept over a long time.

**Rule from it**: a check that types much runs in a virtual machine only. The program refuses it elsewhere.

## R6: Phones

Operating other apps is out of scope (operator, 2026-12-22). For the record: Google Play prohibits any use of the
accessibility interface that lets an app "autonomously initiate, plan, and execute actions or decisions"
(<https://support.google.com/googleplay/android-developer/answer/10964491>), and no public interface for it was found on iOS.

## R7: The lock today

The lock exists for tool calls only. `src/lib/actions/runner.ts` refuses an action that is not `agentCallable` when the
**caller** is an agent; without a caller it assumes the user. A click of desktop control in the page of the agent profiles
arrives as the user and would pass.

Two points have to refuse while an agent has pointer and keyboard:

1. **The action runner**: every action of the scope `guardrails`. It covers the agent profiles, whose buttons run catalog
   actions (`src/stores/settingsActionHandlers.ts`), and later guardrails by themselves.
2. **The answers to questions**, which go from the window straight to Rust and past the runner, among them
   `respond_tool_permission`, `mcp_call_answer`, `mcp_registration_answer`, `agent_browser_prompt_answer`,
   `browser_bridge_answer`, `extension_permission_resolve`, `files_agent_permission_answer`, `file_share_confirm_answer`,
   `contact_share_confirm_answer`, `sync_rule_confirm_answer`, `admission_decide`. The plan needs the complete list and a check
   that fails when a new answer command lacks the lock.

The state "an agent has pointer and keyboard" belongs in Rust, set by the session. Refusing in Rust is the stronger place; the
runner's handlers end in commands there too. The plan decides whether point 1 can move there completely.

Not covered:

- Other programs. An agent with the right "operate" can use a terminal (FR-017b), also to start input that arrives
  later, while the agent is paused (plan, "Open for the operator").
- A subscription agent's own computer use. Spec 102 leaves Codex' `computer_use` on, so such an agent may already be able to
  click in HaexVault's windows today, and HaexVault does not notice. FR-016c closes this. The plan decides between
  switching it off, keeping its input apart, and a proof that no click can give (FR-035).

## R8: Spoken answers today

- `src-tauri/src/assistant` speaks approvals and choices of the running conversation and takes the spoken answer
  (brought up to date on 2026-12-25, #1557). Open in spec 066: T078, T083 to T086 and T128. A write to the agent memory is
  approved in a window only (spec 097 FR-021).
- Other consent questions (extensions, storages, external agents, devices) do not reach the voice conversation at all.
- ADR 0020 has the pattern: a consent value only the approval module can build, required by the service that acts. The same
  value fits FR-016 and FR-029: a decision needs the consent of a click while no agent has the pointer, or of a clear spoken yes.
- Enrolled voices exist (`speakers.rs`, similarity from 0.5). They may recognise people with a speech impairment less well,
  hence the changing word as a second way (FR-035).
- Echo cancellation removes HaexVault's own output from the microphone where the stream has it (spec 066 T100 to T102);
  its measurement per platform (T103) is open, and sound of other programs can still reach the microphone.

## R9: Drawing attention

WCAG 2.2, 2.3.1 allows at most three flashes per second. Tauri offers the system's request for attention for a window.
`DESIGN.md` has no pattern for a pulsing dialog; it has to be added there with the feature.

## R10: Unlocking by fingerprint (for the later spec)

The official `tauri-plugin-biometric` supports Android, iOS and macOS, not Windows and Linux; only on Android it also encrypts
with a key protected by the fingerprint. The community plugin `tauri-plugin-biometry` 0.3.0-rc.4 adds Windows. Neither covers
Linux. A bare "yes, it was the finger" does not open a vault: its key has to be kept in the device's protected storage.

## R11: Picture and input on Wayland

**Decision**: `ashpd` for the portal session, `pipewire` 0.10.1 (MIT) for the stream, input through the
direct way the portal opens (`ConnectToEIS`, crate `reis`): one connection in which everything keeps its order. The pointer from the stream's cursor
metadata (`cursor_mode` metadata).

The portal's single calls (`NotifyKeyboardKeysym`, `NotifyPointerMotionAbsolute`), which the throwaway test used, are not
taken: COSMIC works on them at the same time, so keys overtake each other; it only taps every key, so no shortcut can be
held; and each character leaves open files waiting. Text goes as `ei_text` in pieces of 100 characters with 250 ms after each,
at most 150 pieces per series (R5, second result). Keys for shortcuts are found in the user's own keyboard table.

A system without `ConnectToEIS`, without the pointer's position or without `login1` gives no access. Without `ei_text` it offers no
keyboard.

**Rejected**: GStreamer, which the throwaway test used: a much larger runtime dependency for one element of a pipeline.
`xcap` and `enigo` on Wayland: R2.

The `pipewire` crate reads the cursor metadata without `unsafe` code in the library.

## R12: Clicks reach what the picture showed

Two rules in the library, for every step with a position:

1. **The pointer is there.** Move, then wait until the reported position is the wanted one (3 pixels of tolerance). Move
   again after 100 ms, three times at most, then fail with `pointer_not_there` and press nothing. This covers the lost first
   move of a session (R5).
2. **The place still looks the same.** Compare the square of 64 × 64 pixels around the position with the same square of the
   picture the agent was given. A clear difference fails with `picture_outdated`. The whole picture is not compared: a
   clock or a video would make every click fail. The threshold is measured in T016.

Where a system does not report the pointer, rule 1 is replaced by asking the system for the position (Windows, macOS, X11).

## R13: One gate for clicks of the agent (FR-016, FR-016b, FR-017)

R7 found two places and asked for a complete list of answer commands. There is a better one: every command of the window
passes `VaultGate::wrap` (`src-tauri/src/vault_gate/invoke.rs`), which already refuses all but a short list once a close
has started.

**Decision**: a second gate at the same place, closed while an agent has pointer and keyboard. It refuses every command that is
not on a list of allowed ones. The list has two parts: commands the window sends by itself or that only read what is no
secret (always allowed), and commands of an area with a right (allowed if the profile of the session has that right).

- A new question or a new setting is refused because nobody listed it: no further list, as FR-016 demands. Forgetting a
  harmless command shows as a refusal in the log, never as a hole.
- `set_pref` is one command for many settings, so it is decided by key, with the same default.
- The user's voice does not pass the gate: the assistant answers in Rust, not through a command.
- Input sent just before a pause or a stop can arrive after it. A fixed time alone is no guarantee, because a busy window takes its
  input late. The gate therefore opens 500 ms after the system took the last input, and only when the window has answered
  a round trip begun after that (`contracts/input-gate.md`).
- The window's commands run as the user (`Caller::User` in `passwords/commands/`) and know no tags. A right with limits therefore
  does not open an area for clicks.

Commands of Tauri plugins (`plugin:…`) do not pass this place. Today they answer no question and change no setting; T029
has a test that fails when `src/` calls one that is not on its list.

**Several vaults**: each open vault is a process of its own (ADR 0003), and the agent of one can click in the window of another.
The library's lock file (one session per device) therefore also says whether the session runs or is paused, and the gate of
every process reads it. In a process that does not own the session no right helps: there the gate lets only the commands
through that are always allowed.

**Rejected**: checks in each answer command (a new one can be forgotten); the lock in `src/lib/actions/runner.ts` (the window
decides there, and it cannot tell who clicked).

## R14: One register for consent questions (FR-016a, FR-029 to FR-032, FR-036)

Eight modules use `PromptPark` (`src-tauri/src/prompt_park.rs`) and others ask beside it, each with its own event and command.
Voice and pause would otherwise need code in each.

**Decision**: a register `src-tauri/src/consent/` of open questions. An entry has kind, facts for the wording, and a function
that takes the yes or no. `PromptPark` gets the facts through a trait its question type has to implement, so a new
question without a wording does not compile. Questions outside `PromptPark` (chat approvals, extensions, devices) register themselves. `PromptPark` ends a question after a fixed time today (5 minutes for the browser's). FR-032 wants it to stay, so
a question ends with its asker instead: when the turn, the call or the connection that waits for it is over. The assistant reads the register and speaks; the desktop session pauses while it is not empty.

**Several vaults**: the register is per process, but the agent of vault A must also wait for a question of vault B. So every
open question takes the library's `DeviceHold`, a shared lock on a file. The session, whoever owns it, looks at it before
each input. The gate of vault B then opens by its own hold and need not know anything of vault A.

**Sound the computer plays** must not answer a question (FR-035), so the protection comes with the voice answers themselves
and not later. HaexVault's own voice is told apart already (`assistant/listen.rs`). While another program plays sound, an answer
counts only with the changing word. Where the system does not tell whether something plays, the changing word is asked for
every yes with an effect for good.

## R15: The system's dialog on Wayland

COSMIC forgets the permission (R5), and the dialog cannot be answered by voice.

**Decision**: access to the screen and the desktop session are two things. The access is the portal's session; the desktop
session is the user's yes to an agent (FR-009). HaexVault can keep the access while the vault is open, by a right of the
agent profile that is off by default (FR-015a). Then the system's dialog comes once, with the first session, and every later
start is a spoken yes. Whether the access is kept is decided at the end of each session by the profile it ran with. While no
desktop session runs, no picture is read. The system shows its own sign for sharing all that time; the text of the right says
so. The right has no effect where the system does not ask each time (Windows, macOS, X11).

**Rejected**: a device setting beside the profile (first proposal). What an agent may do is decided in its profile, and a second
place for it would only be harder to find (operator, 2026-12-25).

Where a system returns a restore token, it is stored in the vault for this device and used.

## R16: Stop, everywhere visible

| System         | Stop window                                                          | Other ways                    |
| -------------- | -------------------------------------------------------------------- | ----------------------------- |
| COSMIC, KDE    | Tauri window as a layer surface (`gtk-layer-shell` 0.8.2, for GTK 3) | voice, own movement           |
| GNOME Wayland  | not possible; a notification with a stop button                      | voice, own movement           |
| X11            | Tauri window, always on top                                          | voice, own movement, shortcut |
| Windows, macOS | Tauri window, always on top, not in the capture                      | voice, own movement, shortcut |

The KDE and GNOME rows are from the protocols they are known to offer and were not run. `gtk-layer-shell` has had no
release since 2024-12, as GTK 3 itself; it stays as long as Tauri uses GTK 3. A surface of its own with
`smithay-client-toolkit` was rejected: it would have to draw text and buttons itself.

## R17: Element list

- Linux: AT-SPI through `atspi`. Under Wayland a program does not know where its window is, so positions of elements
  are expected to be useless there. Elements are operated by their own interface instead (press, set text), and marks are drawn
  on the picture only where positions are true (X11, Windows, macOS).
- Programs often build their list only when the system says that an assistive tool runs. The library switches that on for the
  time of a session and restores it.
- To be checked on COSMIC in T045, with a GTK, a Qt, an Electron and a Firefox window.

**Result on Windows** (2026-12-26, Windows 11 in a virtual machine: a Windows Forms window, Notepad, Calculator, Edge):

- The system's own search over a whole window is of no use with Chromium: it found 36,000 elements in 19 s, most of them many
  times. The library goes through the window level by level and has a page of Edge with 776 elements in 0.7 s. Chromium lists its
  page only after it was asked for the first time.
- Windows presses a few elements, above all entries of older lists, by clicking with the real mouse. That would skip the checks
  of R12, so the library holds such clicks back and the step fails with `invalid_step`.
- The numbers a program gives its elements are not always unique, and some programs use an element again for another row. An
  element is therefore known by everything that is told of it, its name and place included, and is operated only while it still
  has the name it was listed with. A row that takes over name and place of another cannot be noticed.
- Some programs accept a text and do nothing. The text is read back, and the step fails if it is the old one or cannot be read.
  Nothing is known of a password field after its text was set.
- A program may do what belongs to a press only after the step has ended, also after a stop.

## R18: Agents with a computer use of their own (FR-016c)

HaexVault sees only its own input. Clicks of Codex' `computer_use` look like the user's, so the gate of R13 does not close.
Three ways: switch it off; keep its input apart (no system offers that); decide by a proof no click can give while such an
agent runs.

**Decision** (operator, 2026-12-25): switch it off (`computer_use` joins the features `src-tauri/src/adapters/cli_delegate/web_block.rs` turns off) and
offer HaexVault's own tools instead, which have a right, a stop and a log. This changes operator decision 3 of spec 102.
