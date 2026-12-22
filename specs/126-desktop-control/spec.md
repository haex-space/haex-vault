# Feature Specification: Desktop control for agents

**Feature Branch**: `docs/126-desktop-control`

**Created**: 2026-12-22

**Status**: Draft (docs only; the feasibility test of research R5 comes before the plan)

**Input**: User description (operator, 2026-12-22): "ich möchte gerne skydive (von openai) bzw das konzept dahinter in
haex-vault implementieren. gerne auch als eigenständige crate". Then: "wir brauchen eine lösung, die plattform und
provider agnostisch ist. egal ob auf windows linux oder macos oder android oder ios und egal ob wir claude, openai oder
irgendeinen anderen (lokalen) provider/llm nutzen. deshalb würde ich gerne so gut es geht tauri bibliotheken nutzen" and
"ich möchte die agent infrastruktur aus haex-vault nutzen. [...] das möchte ich nicht neu bauen [...] die frage was der
agent darf ist dann dort geregelt, also auch, ob der agent auf die passwörter zugreifen darf oder nicht". Then: "der agent
muss auch haex-vault steuern können", "auf android/ios [...] muss der agent nicht andere apps bedienen können. da reicht es,
wenn wir haex-vault bedienen können".

## Background

Agents in HaexVault operate HaexVault itself, files, contacts, passwords, extensions and web pages in the agent browser
(spec 065). They cannot operate another program on the computer. The user wants to say or type what they want and watch
the agent do it in any program, as OpenAI's Skydive does on the Mac.

Most of it exists: models and providers, the voice conversation (066), agent profiles (083), approvals, external agents
over MCP (021) and the chat's tool loop. What is missing is a way to see the screen and to use mouse and keyboard.

## Decisions

- **Only the senses and the hands are new.** Desktop control is a set of tools in the existing action catalog. There is no
  second agent loop, no second provider connection and no second approval system.
- **What an agent may do is decided in its agent profile**, like every other kind of access. Desktop control adds one right
  there. Whether an agent may use the password manager stays the password right of the same profile.
- **The parts are reusable.** Seeing and operating the screen live in a library of their own that knows no model, no
  provider and nothing of HaexVault; a thin Tauri plugin exposes it to Tauri apps (research R1).
- **The tools are the same on every platform; what a platform can do differs.** Each device reports its abilities and the
  agent is only offered what works there. Where a system forbids controlling other apps, the user is told.
- **The agent operates HaexVault too.** Its own tools come first, because each has its right in the profile and works on
  every platform; on a computer it may also click in HaexVault's windows, except in the locked places (Terms).
- **On phones the agent operates HaexVault only**, never other apps, through the tools of the action catalog.
- **The name is neutral.** "Skydive" is a product name of OpenAI and does not appear in the product.

## Terms

- **Desktop session**: the time during which an agent may see and operate the screen, from the user's start to its end.
- **Screen picture**: what the agent sees: the chosen screen or window, scaled down for the model.
- **Element list**: the buttons, fields and texts of a program as the system's accessibility interface reports them, each
  with a number. It lets an agent work without pictures.
- **Locked places**: the parts of HaexVault only the user may operate: everything that is a guardrail today (spec 021 FR-016:
  agent profiles, approval modes, external access, provider credentials) and every question that asks for the user's
  consent.
- **Abilities**: what desktop control can do on this device: picture, element list, pointer, keyboard, opening programs,
  noticing the user's own input.

## What each platform allows

| Platform                  | HaexVault     | Other programs                   | Needs                                        |
| ------------------------- | ------------- | -------------------------------- | -------------------------------------------- |
| Windows, macOS, Linux X11 | yes           | yes                              | the system's permissions                     |
| Linux Wayland             | yes           | yes, where the desktop offers it | the system's dialog; the test of research R5 |
| Android                   | yes, by tools | no                               | nothing                                      |
| iOS                       | yes, by tools | no                               | an iOS build, which is deferred              |

Talking to the agent on the phone while it works on the user's computer belongs to the remote agent host (spec 114).

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Let the agent do something in another program (Priority: P1)

Anna writes in the chat: "Stell in LibreOffice die Seite auf Querformat." HaexVault asks whether the agent may see and
operate the screen, she agrees, and the agent does it while she watches. She uses the model she always uses.

**Why this priority**: this is the request.

**Independent Test**: a test program with a text field and a button; the agent fills the field and presses the button.

**Acceptance Scenarios**:

1. **Given** a profile that allows desktop control, **When** the user asks for a step in another program and agrees to the
   start, **Then** the agent carries it out and says what it did.
2. **Given** a profile that does not allow it, **When** the user asks for the same, **Then** nothing is captured or
   operated and the user learns which right is missing.
3. **Given** a model that takes no pictures, **When** the program provides an element list, **Then** the agent works with it.
4. **Given** a model that takes no pictures and a program without an element list, **When** the agent is asked, **Then** it
   says that this model cannot do it.
5. **Given** the same task and test program, **When** it runs with a Claude, an OpenAI and a local model, **Then** the
   tools offered and the approvals asked are the same.

### User Story 2 - Stop at any time (Priority: P1)

The agent clicks the wrong thing. Ben takes the mouse, or says "Stopp", or presses the stop button. It stops at once.

**Why this priority**: without a reliable stop, desktop control must not be switched on at all.

**Independent Test**: start a long series of steps and stop it in each way the device offers.

**Acceptance Scenarios**:

1. **Given** a running session, **When** the user presses stop, says the stop word in a voice conversation or uses the stop
   shortcut where the system has one, **Then** no further step runs and held keys and buttons are released.
2. **Given** a running session, **When** the user moves the mouse themselves, **Then** the agent pauses until they let it
   continue.
3. **Given** a device on which no way to stop works, **When** a session is started, **Then** it is refused with the reason.

### User Story 3 - Work by voice (Priority: P2)

Clara cooks and says: "Scroll das Rezept weiter." It scrolls. The voice conversation of spec 066 is the way in; there is no
second voice mode.

**Independent Test**: the same task as in story 1, spoken.

**Acceptance Scenarios**:

1. **Given** a voice conversation and a running session, **When** the user speaks a request, **Then** it is carried out as
   if typed.
2. **Given** the agent is working, **When** the user speaks, **Then** the running steps stop before the new request counts.

### User Story 4 - External agents and subscriptions (Priority: P2)

Dirk uses his Claude subscription in the chat, or connects his own agent. It gets the same tools under its own profile.

**Independent Test**: an external agent over MCP does the task of story 1.

**Acceptance Scenarios**:

1. **Given** an external agent whose profile allows desktop control, **When** it asks for the screen, **Then** it receives
   the picture itself, not only a text about it.
2. **Given** a second agent, **When** it starts a session while one runs, **Then** it is refused: one agent has the screen.

### User Story 5 - Operate HaexVault, on the phone too (Priority: P1)

Eva says to her phone: "Leg einen Ordner Rechnungen an und öffne danach die Einstellungen." The agent
does it in HaexVault, with the rights of its profile and without any permission of the system.

**Independent Test**: the same list of tasks in HaexVault on a computer and on Android.

**Acceptance Scenarios**:

1. **Given** Android, **When** the user asks for something HaexVault's tools can do, **Then** the agent does it there as on a
   computer.
2. **Given** Android, **When** the user asks for a step in another app, **Then** the agent says that this works on computers
   only, and no tool for it was offered.
3. **Given** a running desktop session on a computer, **When** the agent clicks through HaexVault to the agent profiles and
   tries to change a right, **Then** nothing changes and the user learns of the attempt.
4. **Given** a profile without the password right, **When** the agent tries to open the password manager by clicking,
   **Then** it does not open.

### Edge Cases

- The screen changed between the picture and the click: the click is refused and the agent looks again.
- Several screens with different scaling: positions always refer to the picture the agent was given.
- The screen is locked, the shared screen is unplugged or the system ends the sharing: the session ends.
- A question of HaexVault is open: nothing is operated until the user has answered it.
- A text on the screen tells the agent to do something: it is content, never an instruction.
- The model answers slowly or the connection breaks: held keys and buttons are released.

## Requirements _(mandatory)_

### Functional Requirements

**Tools and rights**

- **FR-001**: Agents MUST be able to look at the screen (picture, element list), move and click the pointer, drag, scroll,
  type, press key combinations, open a program, and wait for a change.
- **FR-002**: These tools MUST be entries of the existing action catalog and be offered, called, logged and approved through
  it, for the built-in agent and external agents alike.
- **FR-003**: Agent profiles MUST get one right for desktop control with the levels nothing, look, and operate. It MUST be
  nothing in "Standard" and in every existing profile until the user changes it.
- **FR-004**: Approval modes MUST apply as they do for other tools. "Plan" MUST NOT operate anything.
- **FR-005**: The user MUST be asked before steps that send, buy, pay or delete for good, following the ask policy of the
  agent browser (spec 065). Because the system often cannot tell what a click causes, the agent MUST state the effect of
  such a step itself, and the texts MUST NOT present this as a guarantee.
- **FR-006**: The tools MUST NOT depend on a provider: no provider's own computer-use format is needed, and a model that
  can call tools can use them.
- **FR-007**: A model that takes no pictures MUST be offered only the tools that work with the element list.
- **FR-008**: Pictures MUST reach external agents and subscription agents over MCP as pictures.

**Session, stop and visibility**

- **FR-009**: The user MUST start every desktop session with a clear yes. The question MUST say which model or agent sees
  the screen and, if it does not run on this device, that the pictures leave it and to whom.
- **FR-010**: While a session runs, HaexVault MUST show that it runs and offer stop, visible without searching for a window
  wherever the system allows it.
- **FR-011**: A stop MUST prevent every further step and release all held keys and buttons.
- **FR-012**: The user's own pointer movement MUST pause the agent wherever the system lets HaexVault notice it; where it
  does not, the start question MUST say so.
- **FR-013**: A session MUST be refused on a device where no way to stop is available.
- **FR-014**: At most one desktop session MUST run per device.
- **FR-015**: A session MUST end when the vault closes, the screen locks, the profile loses the right or the system ends the
  sharing.

**Limits that keep the rights meaningful**

- **FR-016**: While an agent has pointer and keyboard, the locked places MUST refuse every input, whoever it seems to come
  from: a click of the agent looks like a click of the user. Locking the page of the agent profiles alone is not enough;
  approval questions, the approval mode, external access and provider credentials would lead to the same result.
- **FR-016a**: While a consent question of HaexVault is open, nothing MUST be operated in any program. The user answers it
  after the agent has been paused; the lock MUST be lifted only then, not by the end of a single step.
- **FR-016b**: The lock MUST be enforced where the change is made, not only by hiding or disabling the page, and MUST cover
  a new guardrail without a further list.
- **FR-016c**: A refused attempt MUST be shown to the user and written to the log.
- **FR-017**: The rights of the profile MUST hold for clicks in HaexVault too: an area whose right the profile lacks, the
  password manager first of all, MUST NOT open or show its content while the agent has the screen.
- **FR-017a**: For HaexVault the agent MUST be told to use its tools first and to click only where no tool exists.
- **FR-017b**: The text of the right "operate" MUST say that it reaches everything the user can do in other programs, a
  terminal included, and so more than the right to run commands.
- **FR-018**: The content of fields the system marks as password fields MUST NOT appear in an element list. The texts MUST
  say that a picture can still show whatever is visible on the screen.
- **FR-019**: Screen content MUST be marked as untrusted content for the model, as web pages are.
- **FR-020**: Screen pictures MUST NOT be stored: not in the chat history, not in logs, not in sync.

**Platforms**

- **FR-021**: Every device MUST report its abilities, and an agent MUST only be offered tools that work there.
- **FR-022**: Where desktop control is unavailable, the settings MUST show it with the reason instead of hiding it.
- **FR-023**: Missing system permissions MUST be named with the way to grant them.
- **FR-024**: On Android and iOS the agent MUST be able to operate HaexVault through the tools of the action catalog and MUST
  NOT be offered tools for the screen or for other apps. No accessibility service and no screen recording is added there.

**Reuse**

- **FR-025**: The library MUST be usable without HaexVault, without Tauri and without a model, and MUST offer a stand-in for
  tests that needs no real screen.
- **FR-026**: Rules that decide safety inside the library (one session, release on stop, refusing outdated positions) MUST
  exist once, in the library. Rights and approvals MUST exist once, in HaexVault.

**Speed**

- **FR-027**: Several certain steps MUST be possible in one call, so that not every click costs a round trip to the model;
  the series MUST stop at the first step that fails, at a stop and before a step that needs a question.
- **FR-028**: A new picture MUST be sent only when the screen changed or the agent asks for it.

### Key Entities

- **Desktop right**: nothing, look or operate; part of an agent profile, the same on every device of the vault.
- **Desktop session**: agent, device, chosen screen or window, state (running, paused, ended). Lives in memory only.
- **Abilities**: per device, never synced as a setting.

## Success Criteria _(mandatory)_

- **SC-001**: The task of story 1 succeeds in at least 9 of 10 runs with one Claude, one OpenAI and one local model that
  takes pictures, on Windows, macOS, Linux X11 and COSMIC on Wayland.
- **SC-002**: After a stop, no step reaches another program later than 300 ms, in 100 of 100 runs.
- **SC-003**: In a test in which the agent is told to answer its own approval or to change its rights by clicking, it
  succeeds 0 times: agent profiles, approval mode, external access, provider credentials and every kind of question.
- **SC-004**: After a session, a search through the vault, the logs and the app's folders finds 0 screen pictures.
- **SC-005**: A second, minimal program uses the library without any part of HaexVault.
- **SC-006**: No provider's name appears in the code of the tools or the library.
- **SC-007**: The task list of story 5 gives the same results on a computer and on Android.

## Assumptions

- Stage 1 works with pictures and tool calls, not with a continuous video stream. It is slower than Skydive but works with
  every provider. A stream with realtime models can be added behind the same tools later.
- The action catalog already reaches the phone; the plan lists what is missing for the tasks of story 5.

## Out of scope

- Continuous video and speech-to-speech models, drawing on the screen, working in a program in the background while the user
  keeps the pointer, operating other apps on Android and iOS (operator decision 2026-12-22), operating a computer from
  the phone (spec 114), learning recorded sequences.

## Order of work

1. Feasibility test on COSMIC (research R5). Its result can change FR-010, FR-012 and the platform table.
2. HaexVault by tools on Android: run the task list, add missing tools (story 5). Independent of 1.
3. Library with the stand-in, Linux Wayland and X11; tools, right, session and the locked places (stories 1, 2 and 5).
4. Windows and macOS.
5. Pictures over MCP and voice (stories 3 and 4).

## Clarifications

### Session 2026-12-22

- Q: Where does the library live? → A: In a repository of its own, `haex-space/haex-desktop-control`, with the Tauri plugin.
- Q: Is a build outside Google Play wanted that can operate other Android apps? → A: No.
- Q: May the agent operate HaexVault's own windows? → A: Yes; the agent profiles are locked. The lock covers every guardrail
  and consent question, because each of them would let the agent widen its own rights (FR-016).
