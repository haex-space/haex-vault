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
- **Element list**: `atspi` 0.30.0 (Linux), `uiautomation` 0.26.0 (Windows), the system's accessibility interface (macOS). No
  maintained library covering all three was found.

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
- **Gap**: `src-tauri/src/mcp_server` has no code that passes on pictures (found by search, to be confirmed with a call), so
  external and subscription agents would get text only. FR-008 closes it, for the browser's screenshot too.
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

- Other programs. An agent with the right "operate" can use a terminal (FR-017b).
- A subscription agent's own computer use. Spec 102 leaves Codex' `computer_use` on, so such an agent may already be able to
  click in HaexVault's windows today, and HaexVault does not notice. FR-016c closes this. The plan decides between
  switching it off, keeping its input apart, and a proof that no click can give (FR-035).

## R8: Spoken answers today

- `src-tauri/src/assistant` speaks approvals and choices of the running conversation and waits, but the answer is not used:
  `driver/effects.rs` logs that it "is left to the window". Tasks T076 to T090 of spec 066 (stories 3 and 4) are open.
- Other consent questions (extensions, storages, external agents, devices) do not reach the voice conversation at all.
- ADR 0020 has the pattern: a consent value only the approval module can build, required by the service that acts. The same
  value fits FR-016 and FR-029: a decision needs the consent of a click while no agent has the pointer, or of a clear spoken yes.
- Enrolled voices exist (`speakers.rs`, similarity from 0.5). They may recognise people with a speech impairment less well,
  hence the changing word as a second way (FR-035).
- Echo suppression (spec 066, story 2) is open. Until then sound of the computer's own loudspeaker can reach the microphone.

## R9: Drawing attention

WCAG 2.2, 2.3.1 allows at most three flashes per second. Tauri offers the system's request for attention for a window.
`DESIGN.md` has no pattern for a pulsing dialog; it has to be added there with the feature.

## R10: Unlocking by fingerprint (for the later spec)

The official `tauri-plugin-biometric` supports Android, iOS and macOS, not Windows and Linux; only on Android it also encrypts
with a key protected by the fingerprint. The community plugin `tauri-plugin-biometry` 0.3.0-rc.4 adds Windows. Neither covers
Linux. A bare "yes, it was the finger" does not open a vault: its key has to be kept in the device's protected storage.
