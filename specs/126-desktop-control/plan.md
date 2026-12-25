# Implementation Plan: Desktop control for agents

**Branch**: `docs/126-feasibility` | **Date**: 2026-12-25 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/126-desktop-control/spec.md`

## Summary

A library of its own, `haex-desktop-control`, sees the screen and moves pointer and keyboard. It keeps the rules that must not
depend on its user: one session per device, stop at any moment, no click without a confirmed pointer, no click on a picture
that is outdated. HaexVault adds six tools to the action catalog, one right in the agent profile, and the questions to the user.

Two pieces in HaexVault make it safe, and both are useful without it. **One register** holds every open consent question, so
that each can be answered by voice and the agent pauses while one is open. **One gate** at the entrance of all window
commands refuses everything that is not expressly allowed while an agent has the pointer, so that a click of the agent never
answers a question, also not one that is added later.

The first system is Linux with Wayland on COSMIC, where the feasibility test of research R5 succeeded. The decisions are in
[research.md](research.md) (R1 to R18).

## Technical Context

**Language/Version**: Rust (the repository's toolchain); TypeScript and Vue 3 (Nuxt).

**Primary Dependencies**: new in the library: `ashpd` 0.14.3 and `pipewire` 0.10.1 (Wayland), `windows` 0.101 (Windows), later `atspi` 0.30.0, `xcap` 0.11.0,
`enigo` 0.6.1, `uiautomation` 0.26.0. New in haex-vault: the library, `gtk-layer-shell` 0.8.2 on Linux, later
`tauri-plugin-global-shortcut`. New system libraries on Linux: `libpipewire`, `libgtk-layer-shell`.

**Storage**: rows in the existing table of rights and device preferences; one migration, for the table of the system's
token. See [data-model.md](data-model.md).

**Testing**: `cargo test` with the stand-in, `node --test scripts/check-*.ts`, a device check that operates only its own window,
Xvfb in CI for X11, the tool evaluation for models.

**Target Platform**: Linux Wayland (COSMIC first), then X11, Windows, macOS. Android and iOS get no screen tools.

**Project Type**: desktop and mobile app (Tauri 2 + Nuxt) and a library in its own repository.

**Performance Goals**: after a stop no step reaches a program later than 300 ms (SC-002). On COSMIC a move was reported back
after 18 ms in the median.

**Constraints**: pictures only in memory; the library knows no model and no provider; nothing without the user's yes.

**Scale/Scope**: one session per device; at most 20 steps per call; more than 500 window commands behind the gate.

## Constitution Check

_Gate from `.specify/memory/constitution.md` and `.spaex/constitution.md`; checked before the research and again after
the design, with the same result._

| Principle                              | Status                                                                                            |
| -------------------------------------- | ------------------------------------------------------------------------------------------------- |
| No secrets in git, no local paths      | Pass. The restore token stays in the vault.                                                       |
| Pinned revisions                       | Pass. haex-vault pins the library by revision.                                                    |
| Relay unavailability never blocks work | Not touched.                                                                                      |
| No concealment                         | Pass. Every session, refusal and spoken answer is shown and logged.                               |
| Existing code first (graphify)         | Pass. See Reuse. The graph has nothing for the screen, a register of questions, or such a gate.   |
| Files under 500 lines                  | Pass. New modules of their own; `agent_browser/executor.rs` (486) is not extended.                |
| UI feedback, DESIGN.md building blocks | Pass. Errors are toasts; "running" and "paused" are standing states. See UI Building Blocks.      |
| Everything through the Nix dev shell   | Pass. Both system libraries go into `flake.nix`.                                                  |
| Every system                           | Pass with stages: a system without support shows the reason (FR-022), and each has its own phase. |

## Reuse

**Reused as it is**

- `NativeExecutor`, `NativeCall`, `NativeReply` with pictures: `src-tauri/src/chat/tools/native_action.rs`
- `VaultGate::wrap`, the entrance of all window commands: `src-tauri/src/vault_gate/invoke.rs` (gains the second gate, its rule
  for closing stays)
- `covers_scope`, the decision by right: `src-tauri/src/mcp_server/grants/coverage.rs`
- `chat::approvals::resolve` and the classification of a spoken yes or no: `src-tauri/src/chat/approvals.rs`,
  `src-tauri/src/assistant/approval.rs`
- Enrolled voices: `src-tauri/src/assistant/speakers.rs`
- The agent log: `src-tauri/src/mcp_server/agent_log.rs`

**Extended**

- `PromptPark`: `src-tauri/src/prompt_park.rs`. Its question type has to state the facts for the wording, and it registers
  each question. Touches all eight modules that use it.
- `Rights` and its rows: `src-tauri/src/mcp_server/grants.rs`, `grant_rows.rs`, `src/lib/agents/rights.ts`. Two groups more.
- `ACTION_SCOPE_IDS`: `src/lib/actions/scopes.ts`. Two scopes more.
- `NEED_IMAGES`: `src-tauri/src/chat/turn/images.rs`. One name more.
- `native_result`: `src-tauri/src/mcp_server/results.rs`. Passes on pictures; the browser's screenshot gains by it.
- `marks.rs`: `src-tauri/src/agent_browser/marks.rs`. Moved out of the browser when the second user comes (phase 6).
- The voice conversation: `src-tauri/src/assistant/`. Speaks every registered question; stop word and speaking reach the session.

**New**

- The library. `agent_browser` was looked at: it steers a page over Chrome's protocol; element numbers, positions and pause are
  tied to tabs and documents. Taken over as patterns are the outdated view (`view.rs`), the pause (`session_pause.rs`) and the
  echo of own input.
- `src-tauri/src/consent/`, the register. `PromptPark` was looked at: it holds the questions of one kind each and knows
  nothing of the others; five kinds do not use it.
- `src-tauri/src/desktop/`: session, gate, executor, questions, access, stop window. `BrowserSessions` was looked at: one session
  per agent and many at once, while the screen has one for all.
- `src/lib/actions/desktopActions.ts`, `src/stores/desktopSession.ts`.

## UI Building Blocks

**Reused as it is**

- `ShadcnAlertDialog*` for the questions, `UiButton`, `SettingsGroup`, `SettingsRow`, `SettingsSelect`, `ShadcnSwitch`
- `PermissionWarning` for what "Bedienen" reaches: `src/components/extensions/PermissionWarning.vue`
- `AgentsPrompts` as the place of agents' questions: `src/components/agents/Prompts.vue`
- `toast` for errors and for a refused click

**Extended**

- `AgentsRightsFields` (`src/components/agents/RightsFields.vue`): the rows "Bildschirm und Eingabe" and "Per Sprache
  entscheiden".
- The dialogs of consent questions: they pulse while open. Line for `DESIGN.md`, section 6: "**Consent question**: the dialog
  pulses with its outline, once per second at most, and asks the system for attention; with reduced motion a strong
  standing outline takes its place. It stays until it is answered."

**New**

- `AgentsDesktopRightsFields`, `src/components/agents/DesktopRightsFields.vue`. `BrowserRightsFields` was looked at: its levels
  are per website. Line: "`AgentsDesktopRightsFields`: what an agent may do on the screen: nothing, look, operate, with what
  each reaches".
- `AgentsDesktopQuestionDialog`, `src/components/agents/DesktopQuestionDialog.vue`. `CallRequestDialog` was looked at: it asks
  about one call of an external agent with its input, not about a purpose and a receiver of pictures. Line:
  "`AgentsDesktopQuestionDialog`: start of a desktop session, a series of steps, a step that cannot be undone".
- `AgentsDesktopStopBar`, `src/components/agents/DesktopStopBar.vue`, alone in a small window above all others. Nothing
  existing is shown outside HaexVault's window. Line: "`AgentsDesktopStopBar`: agent and state, stop, pause or continue;
  always above other programs; stop is the largest control".
- A cover over an area the agent may not see: a state of the workspace shell in `src/components/wm/`. Line in section 5.

**Feedback**: a running and a paused session are standing states in the bar. A refused click is a toast with "Übernehmen".

## Project Structure

### Documentation (this feature)

```text
specs/126-desktop-control/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── library.md
│   ├── desktop-tools.md
│   └── input-gate.md
└── tasks.md
```

### Source Code

```text
haex-space/haex-desktop-control        # own repository
├── crates/haex-desktop-control/       # rules, stand-in; wayland/, linux/, x11/, windows/, macos/
└── crates/tauri-plugin-haex-desktop/

src-tauri/src/                         # haex-vault
├── consent/                           # register of open questions (new)
├── desktop/                           # session, gate, executor, prompts, access, stop_window (new)
├── prompt_park.rs
├── vault_gate/invoke.rs
├── assistant/
└── mcp_server/                        # grants, results
src/
├── components/agents/                 # rights, question, stop bar
├── lib/actions/desktopActions.ts
├── pages/desktop-stop.vue
└── stores/desktopSession.ts
```

**Structure Decision**: what works without HaexVault is in the library; what decides about rights and asks the user is in
HaexVault. haex-vault uses the library directly. The Tauri plugin is for other apps and gets its content once haex-vault
has shown what an app needs.

## Delivery

| PR  | Repository | Content                                                      | Stories |
| --- | ---------- | ------------------------------------------------------------ | ------- |
| L1  | library    | Rules and stand-in                                           | none    |
| L2  | library    | Linux Wayland                                                | none    |
| A   | haex-vault | Register, answers by voice, safe from played sound           | 6       |
| B   | haex-vault | Right and gate                                               | 1, 2, 5 |
| C   | haex-vault | Tools, session, stop window, voice: **first usable version** | 1, 2, 3 |
| L3  | library    | Element list, X11                                            | 1       |
| D   | haex-vault | Elements, marks, X11                                         | 1, 2    |
| E   | haex-vault | Protected settings by voice                                  | 6       |
| F   | haex-vault | The phone operates HaexVault                                 | 5       |
| G   | haex-vault | External agents and subscriptions                            | 4       |
| L4  | library    | Windows                                                      | none    |
| L5  | library    | macOS                                                        | none    |
| H   | haex-vault | Windows and macOS                                            | 1, 2    |

L4 and L5 come right after L2 and before L3 (operator, 2026-12-25): L4 is tested in a virtual machine, L5 needs people with a
Mac, who can help from January 2027. H needs C.

L1 and L2 go beside A. B needs A; C needs L2 and B. E, F and the pictures of G do not wait for C. Each pull request goes against
`main` after the one it needs has landed. T057 goes with C or before it: C already serves external agents. A pull request that would
pass 500 changed lines is split along its tasks.

The specification has the phone before the library in its "Order of work". Neither needs the other, so this plan puts the
first usable version on the computer first.

## Open for the operator

1. **Subscription agents with a computer use of their own** (research R18). **Decided on 2026-12-25**: it is switched off, and
   they get HaexVault's tools instead. This changes decision 3 of spec 102. Built in phase 9; until then FR-016c is not met,
   also after PR C: a subscription agent's own clicks pass the gate.
2. **Keeping access to the screen while the vault is open** (research R15). **Decided on 2026-12-25**: a right of the agent
   profile, off by default, no setting of its own (FR-015a). Without it COSMIC
   asks before every session, which cannot be answered by voice. PR C works without it: every session asks the system.
3. **Ways into the password manager beside the gate** (FR-017). The browser extension in the user's own browser (spec 049)
   and a HaexVault extension with a password permission reach entries whatever the profile of the session says, and an
   agent that operates can click in both. Also, the password right "read" shows an agent titles only, while the window it
   opens for clicks shows usernames and addresses too. Needed before PR C.
4. **Delayed input from a terminal** (research R7). An agent that operates can start a script that clicks later, while a
   question pauses it and clicks count as the user's (FR-016a, SC-003). The gate cannot tell them apart. Accept it as part
   of what "Bedienen" reaches, or ask for the proof of FR-035 for every question while a session is open. Needed before PR C.
5. **Writes to the agent memory** are approved in a window only (spec 097 FR-021, the user has to see the whole text),
   which FR-029 ("every kind of consent question by voice") does not except. Needed for PR A.
