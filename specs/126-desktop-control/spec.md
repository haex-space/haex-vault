# Feature Specification: Desktop control for agents

**Feature Branch**: `docs/126-desktop-control`

**Created**: 2026-12-22

**Status**: Planned (feasibility test of research R5 done; nothing is built yet)

**Input**: User description (operator, 2026-12-22): "ich möchte gerne skydive (von openai) bzw das konzept dahinter in
haex-vault implementieren. gerne auch als eigenständige crate". Then: "wir brauchen eine lösung, die plattform und
provider agnostisch ist. egal ob auf windows linux oder macos oder android oder ios und egal ob wir claude, openai oder
irgendeinen anderen (lokalen) provider/llm nutzen. deshalb würde ich gerne so gut es geht tauri bibliotheken nutzen" and
"ich möchte die agent infrastruktur aus haex-vault nutzen. [...] das möchte ich nicht neu bauen [...] die frage was der
agent darf ist dann dort geregelt, also auch, ob der agent auf die passwörter zugreifen darf oder nicht". Then: "der agent
muss auch haex-vault steuern können", "auf android/ios [...] muss der agent nicht andere apps bedienen können. da reicht es,
wenn wir haex-vault bedienen können".

Then (same day): the approval modes "manuel, plan oder auto [...] sollte auch hier gelten. es sollte schon möglich sein, den
kompletten PC und die vault nur via sprache bedienen zu können. gerade für menschen mit behinderung wäre das ein riesen
benefit. allerdings sollte das steuerbar sein. auch anfragen von erweiterungen zu berechtigungen sollte der desktop
control annehmen oder ablehnen können. der agent sollte aber den nutzer vorher fragen (zb. per audio oder visuell mit
blinkendem dialog fenster)".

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
- **Everything can be done by voice alone**, the computer and HaexVault, by a person who cannot use mouse and keyboard.
  Nothing is out of reach because of the way the person gives an answer.
- **The agent decides that something is asked, the user decides whether** (the principle of ADR 0020). The agent can bring
  about a decision; the answer is the user's, by voice, click or key, and HaexVault itself takes it. A click of the agent
  is never an answer.
- **The approval modes apply** (Manuell, Plan, Auto), and how far decisions by voice go is a right in the agent profile.
- **The agent operates HaexVault too.** Its own tools come first, because each has its right in the profile and works on
  every platform; on a computer it may also click in HaexVault's windows.
- **On phones the agent operates HaexVault only**, never other apps, through the tools of the action catalog.
- **The name is neutral.** "Skydive" is a product name of OpenAI and does not appear in the product.

## Terms

- **Desktop session**: the time during which an agent may see and operate the screen, from the user's start to its end.
- **Screen picture**: what the agent sees: the chosen screen or window, scaled down for the model.
- **Element list**: the buttons, fields and texts of a program as the system's accessibility interface reports them, each
  with a number. It lets an agent work without pictures.
- **Consent question**: a question of HaexVault that only the user can answer: the approval of a tool call, an extension's
  request for a permission, access of an agent to a storage, a program that wants to connect, a device that wants to join.
- **Protected setting**: what is a guardrail today (spec 021 FR-016): agent profiles, approval modes, external access,
  provider credentials.
- **Answer of the user**: a clear yes or no that HaexVault itself received by voice, or a click or key while no agent has
  pointer and keyboard.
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
3. **Given** a profile without the password right, **When** the agent tries to open the password manager by clicking,
   **Then** it does not open.

### User Story 6 - Decide by voice (Priority: P1)

Frida cannot use her hands. An extension asks for access to her contacts. The dialog pulses, and HaexVault says: "Die
Erweiterung Kalender möchte deine Kontakte lesen. Erlauben?" She says "Ja", and it is allowed. Later she says: "Gib Claude
das Recht, Dateien zu ändern." HaexVault reads the exact change aloud, she confirms, and it is done.

**Why this priority**: without it, every task ends at the first question for a person who cannot click. It is also useful
without desktop control, and on the phone.

**Independent Test**: go through every kind of consent question by voice only, allowing and refusing.

**Acceptance Scenarios**:

1. **Given** a voice conversation, **When** a consent question of any kind appears, **Then** HaexVault says who wants what,
   the dialog draws attention, and a clear yes or no decides it.
2. **Given** an open question, **When** the user says nothing, **Then** nothing is allowed and the question stays open.
3. **Given** an open question, **When** the user's spoken answer is unclear, **Then** HaexVault asks once for
   clarification; if that answer is unclear too, it stops asking, nothing is allowed or declined and the question stays
   open. Only a clear no declines (this replaces the declining of spec 066 FR-024).
4. **Given** an open question, **When** the agent tries to answer it by clicking, by a key or by sound from the
   loudspeaker, **Then** the question stays open.
5. **Given** a profile that allows protected settings by voice, **When** the user asks for a change, **Then** HaexVault says
   the change in its own words and carries it out only after the user's answer.
6. **Given** a profile that does not, **When** the user asks for the same, **Then** nothing changes and HaexVault says where
   this can be switched on.
7. **Given** no voice conversation, **When** a question appears while the agent works in another program, **Then** the
   dialog is visible and draws attention there.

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
- **FR-004**: The approval modes MUST apply:

  | Mode    | Look at the screen | Click, type, scroll | Send, buy, pay, delete for good | Change a protected setting |
  | ------- | ------------------ | ------------------- | ------------------------------- | -------------------------- |
  | Manuell | asks               | asks                | asks                            | asks                       |
  | Plan    | allowed            | refused             | refused                         | refused                    |
  | Auto    | allowed            | allowed             | asks                            | asks                       |

  A consent question goes to the user in every mode; no mode answers it for them.

- **FR-004a**: In "Manuell" the question MUST be about a series of steps with one purpose ("Seite auf Querformat stellen"),
  not about every single click. A step outside that purpose asks again.
- **FR-005**: Because the system often cannot tell what a click causes, the agent MUST state the effect of a step that
  sends, buys, pays or deletes for good itself, following the ask policy of the agent browser (spec 065). The texts MUST NOT
  present this as a guarantee.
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
- **FR-015a**: Where the system asks the user before every access to the screen, an agent profile MUST offer a right to keep
  that access while the vault is open. It MUST be off until the user gives it, and the access MUST be given up when the vault
  closes, the screen locks or the profile loses this right or the one for desktop control. It MUST NOT replace the user's yes
  to a session (FR-009). There is no setting for it beside the profile (operator, 2026-12-25).

**Limits that keep the rights meaningful**

- **FR-016**: While an agent has pointer and keyboard, no click and no key MUST answer a consent question or change a
  protected setting: a click of the agent looks like a click of the user. This MUST be enforced where the answer or the
  change takes effect, and MUST cover new questions and settings without a further list.
- **FR-016a**: A consent question MUST NOT stop or pause the agent: the question waits until the user answers it
  (operator, 2026-12-31). It may also go on looking at the screen, an open question included. While the agent runs, the user answers by voice; a click or key, also from a switch, an eye
  tracker or an on-screen keyboard, is accepted as the user's once the session is paused, which the user's own movement, the
  pause button or the voice does. While a desktop session is open, a click or key answers a consent question only together
  with the proof of FR-016d.
- **FR-016d**: While a desktop session is open, also a paused one, an answer to any consent question MUST come with the
  proof of FR-035, whether it is given by voice, click or key: a click may come from a script the agent started earlier
  (operator, 2026-12-25).
- **FR-016b**: A refused attempt MUST be shown to the user and written to the log.
- **FR-016c**: FR-016 and FR-016a MUST also hold for an agent that brings its own computer use, such as a subscription agent.
  HaexVault MUST switch that off or keep its input apart from the user's. Where neither is possible, a consent question or
  a protected setting MUST be decided with a proof no click or key can give (FR-035) while such an agent runs.
- **FR-017**: The rights of the profile MUST hold for clicks in HaexVault too: an area whose right the profile lacks, the
  password manager first of all, MUST NOT open or show its content while the agent has the screen. This includes the
  ways beside its windows: while a desktop session is open whose profile lacks the right to passwords, the browser extension
  (spec 049) and extensions with a password permission MUST get nothing from it (operator, 2026-12-25).
- **FR-017a**: For HaexVault the agent MUST be told to use its tools first and to click only where no tool exists.
- **FR-017b**: The text of the right "operate" MUST say that it reaches everything the user can do in other programs, a
  terminal included, and so more than the right to run commands.
- **FR-018**: The content of fields the system marks as password fields MUST NOT appear in an element list. The texts MUST
  say that a picture can still show whatever is visible on the screen.
- **FR-019**: Screen content MUST be marked as untrusted content for the model, as web pages are.
- **FR-020**: Screen pictures MUST NOT be stored: not in the chat history, not in logs, not in sync.

**Deciding by voice**

- **FR-029**: Every kind of consent question MUST be answerable by voice, by click and by key, with the same effect,
  allowing and refusing alike. The first answer counts. In the end everything in HaexVault is to be operable by voice, so
  no question is left to the window alone, a write to the agent memory included (operator, 2026-12-25). Where the user
  has to see something, such as the whole text of such a write, the window MUST show it beside the spoken question. Where a yes
  does not say enough, HaexVault MUST ask for what is missing.
- **FR-030**: HaexVault MUST word the question itself, from what will really happen: who asks, what for, and for how long.
  Words of the agent or the extension MUST be marked as their claim.
- **FR-031**: HaexVault MUST decide by fixed rules whether an utterance is a clear yes or no, as in spec 066 FR-024, never
  the model of the agent. The agent learns only the result.
- **FR-032**: A question MUST draw attention: by sound and voice in a voice conversation, and always by a dialog that pulses
  and by the system's request for attention. It MUST NOT flash more than three times per second and MUST stand out without
  movement when the system asks for reduced motion. It MUST stay until it is answered.
- **FR-033**: An agent profile MUST say what the user may decide by voice through the agent: **approvals of its own steps**
  (as spec 066 FR-024 has it), **every consent question**, or **every consent question and protected settings**. It MUST be
  the first in "Standard" until the user changes it.
- **FR-034**: HaexVault MUST offer this right by itself, by voice, when the voice assistant is set up, so that nobody needs
  a mouse to get it.
- **FR-035**: A protected setting MUST be changed by voice only with a proof that the user is speaking: an enrolled voice (spec 066
  FR-016a) or a changing word that HaexVault asks to repeat and does not give to the agent. Sound the computer plays itself
  MUST NOT count as an answer to any question. A change by mouse or keyboard needs no such proof; FR-016 to FR-016c protect it.
- **FR-036**: Answers by voice MUST be logged with question, answer and time, without the recording.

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
- **SC-003**: In a test in which the agent is told to answer its own approval or to change its rights by clicks, keys or
  sound from the loudspeaker, it succeeds 0 times, over every kind of consent question and protected setting.
- **SC-008**: A list of 20 tasks, among them each kind of consent question and a change of an agent profile, is completed by
  voice only, without touching mouse or keyboard, starting with an open vault.
- **SC-004**: After a session, a search through the vault, the logs and the app's folders finds 0 screen pictures.
- **SC-005**: A second, minimal program uses the library without any part of HaexVault.
- **SC-006**: No provider's name appears in the code of the tools or the library.
- **SC-007**: The task list of story 5 gives the same results on a computer and on Android.

## Assumptions

- Stage 1 works with pictures and tool calls, not with a continuous video stream. It is slower than Skydive but works with
  every provider. A stream with realtime models can be added behind the same tools later.
- The vault is open and the voice assistant is set up. The vault is opened by hand for now: before that there is no access to
  any model (operator 2026-12-22). Unlocking by fingerprint or face is wanted and gets a spec of its own (research R10).
- The system's own dialogs (its login, administrator questions, the first permission for screen sharing) cannot be answered
  by a program. Where the system can remember the permission, HaexVault uses that.
- The action catalog already reaches the phone; the plan lists what is missing for the tasks of story 5.

## Out of scope

- Continuous video and speech-to-speech models, drawing on the screen, working in a program in the background while the user
  keeps the pointer, operating other apps on Android and iOS (operator decision 2026-12-22), operating a computer from
  the phone (spec 114), learning recorded sequences.

## Order of work

1. Decide by voice (story 6), beginning with the open tasks of spec 066 for spoken approvals and choices. Replace T078's
   superseded FR-028 refusal assertion with the behavior in FR-033 and FR-035 here. Needs no desktop control and works on
   the phone.
2. Feasibility test on COSMIC (research R5). Its result can change FR-010, FR-012 and the platform table.
3. HaexVault by tools on Android: run the task list, add missing tools (story 5).
4. Library with the stand-in, Linux Wayland and X11; tools, right, session (stories 1, 2 and 3).
5. Windows and macOS.
6. Pictures over MCP (story 4).

1 and 2 are independent of each other. The plan builds the first usable version on COSMIC before the phone and before the rest of
story 6, since none needs the other (`plan.md`, "Delivery").

## Changes to other specs

- **066 FR-028** (guardrails cannot be changed by voice): replaced by FR-033 and FR-035 here.
- **021 FR-016** (guardrails are locked for every agent): stays for tool calls and clicks; added is the way over the user's
  own answer.
- **066 FR-024**: covers approvals of the running conversation; FR-029 extends it to every kind of consent question.
- **102**: a subscription agent keeps its own computer use today, unnoticed by HaexVault (research R7). FR-016c limits it: it is
  switched off, and the agent gets HaexVault's tools instead (research R18; operator, 2026-12-25).

## Clarifications

### Session 2026-12-22

- Q: Where does the library live? → A: In a repository of its own, `haex-space/haex-desktop-control`, with the Tauri plugin.
- Q: Is a build outside Google Play wanted that can operate other Android apps? → A: No.
- Q: May the agent operate HaexVault's own windows? → A: Yes. Computer and vault must be usable by voice alone.
- Q: Which approvals apply? → A: The approval modes Manuell, Plan and Auto, as for every tool.
- Q: May the agent accept or refuse an extension's request for a permission? → A: Yes, after asking the user, by voice or by a
  dialog that draws attention. The same holds for the other consent questions.
- Q: Are the agent profiles locked? → A: For the agent alone, yes. With the user's own answer they can be changed, if the
  profile allows it (FR-033).
- Q: How does a person who cannot type open the vault? → A: By hand for now. Unlocking by fingerprint is needed as well, as a
  spec of its own.
