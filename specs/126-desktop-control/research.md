# Research: Desktop control for agents

Date: 2026-12-22. Versions and platform tables were read on this day from crates.io and the projects' READMEs. Nothing below
was run yet; what needs a run is in R5.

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
tauri-plugin-haex-desktop   thin Tauri plugin: Android service, permissions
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

## R5: Feasibility test on COSMIC (open, comes first)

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
6. Can HaexVault's own windows be recognised or left out (FR-016, FR-017)? Wayland does not tell a program where its windows
   are. Fallback: share a single window instead of the screen, and hide HaexVault's windows during a session.

## R6: Phones

- **Android**: Google Play: "Any use of the Accessibility API that enables an app to autonomously initiate, plan, and execute
  actions or decisions is strictly prohibited." Assistants and password managers are named as not eligible for the exemption.
  <https://support.google.com/googleplay/android-developer/answer/10964491>
- **iOS**: no public interface to tap, type or read elements in other apps. ReplayKit gives a recording the user starts, without
  control. Apple routes actions across apps through Siri and Shortcuts. Secondary sources only; to be checked against Apple's
  documentation before the plan. iOS is deferred anyway until a licence exists.
