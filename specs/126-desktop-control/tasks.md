---
description: 'Task list for desktop control'
---

# Tasks: Desktop control for agents

**Input**: [spec.md](spec.md), [plan.md](plan.md) (with its `## Reuse` and `## UI Building Blocks`),
[research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: included, in files of their own. A failing test names what it saw.

**Organization**: by the pull requests in `plan.md`, "Delivery"; stories in the labels.

## Format: `- [ ] T### [P?] [US#?] Description with file path`

- **[P]**: different files, no dependency on an unfinished task of the same phase.
- `rs/` stands for `src-tauri/src/`. Paths in phases 1, 2 and those starting with `lib/` are in `haex-space/haex-desktop-control`.
- Everything runs in the Nix dev shell; targeted tests while building, the full local CI before a push.
- A new name that is not in the plan's Reuse section needs a graphify query first.

---

## Phase 1: The library with a stand-in (PR L1, own repository)

**Purpose**: the rules of `contracts/library.md`, tested without a screen. `lib/` stands for `crates/haex-desktop-control/` there.

- [x] T001 Create the repository `haex-space/haex-desktop-control` with the workspace (the Tauri plugin joins it when it gets content), license, `flake.nix` with `libpipewire` and `clang`, and CI for formatting, clippy and tests on Linux, Windows and macOS.
- [x] T002 Types and errors of `contracts/library.md` in `lib/src/types.rs` and `lib/src/error.rs`. `Debug` of a picture shows its size only, of a typed step its length only; a test for each.
- [x] T003 The trait `Backend` and the stand-in in `lib/src/stand_in.rs` (feature `stand-in`): a screen in memory with windows, fields, a password field, a pointer that can lose moves, a user who moves it, and a script for what the system does (ends the sharing, locks).
- [x] T004 [P] One session per device in `lib/src/lock.rs`: a lock file in the user's runtime directory. Tests: a second process gets `busy`; a killed process frees it; `device_state()` tells a second process running and paused; `DeviceHold` of a second process holds the session.
- [x] T005 `Session` in `lib/src/session.rs`: start, pause, resume, stop, release on stop, on drop and after 5 s without the caller. Tests: `look` and `elements` fail while paused and while held; a stop between two characters of a long text; a held key is released in each case.
- [x] T006 Series of steps in `lib/src/series.rs`: stops at the first failure and names it; positions need the last picture; a click needs a confirmed pointer; a place that looks different is refused (research R12). Tests with the stand-in: a lost first move is repeated, three lost moves press nothing.
- [x] T007 [P] `lib/examples/minimal.rs`: a program without Tauri, model or HaexVault that starts a session with the stand-in and with the system (SC-005), and `lib/README.md`.

**Checkpoint**: every rule that decides safety is tested without a screen.

---

## Phase 2: Linux Wayland (PR L2, own repository)

**Purpose**: the way that worked in research R5, now in Rust. `wl/` stands for `lib/src/wayland/`. Built with other file names:
access and ends are in `portal.rs` and `watch.rs`, pointer and keyboard in `direct.rs` and `keys.rs` (research R11).

- [x] T008 Read pictures and the pointer from the cursor metadata with the `pipewire` crate in `wl/stream.rs` (research R11). If that does not work, stop here and tell the operator, before anything is built on it.
- [x] T009 Access through `ashpd` in `wl/access.rs`: one `RemoteDesktop` session with `ScreenCast`, restore token in and out, the answer "refused" told apart from an error, a screen that can be handed back and used again.
- [x] T010 Pictures scaled to the size asked for, `Unchanged` when nothing changed since the last one (FR-028), several screens told by name and size, in `wl/stream.rs` and `lib/src/picture.rs`.
- [x] T011 Pointer in `wl/input.rs`: move and confirm, click, drag, scroll.
- [x] T012 [P] Keyboard in `wl/input.rs`: text as key symbols with the characters of research R5, key combinations with held modifiers.
- [x] T013 The user's own movement in `lib/src/own_movement.rs`: a reported position that is none of those sent in the last 500 ms pauses. Measure on COSMIC how often and how late it is noticed while the agent moves at the same time, which R5 left open, and write the result there.
- [x] T014 [P] `SharingEnded` from the portal and `ScreenLocked` from the login service, in `wl/ends.rs`.
- [x] T015 [P] Open a program by its name from the installed desktop entries, in `lib/src/programs.rs`; several matches are an error that names them.
- [ ] T016 `lib/examples/device_check.rs`: the throwaway test of R5 as a program that operates only its own fullscreen window and stores no picture: 100 clicks, text, own movement, 100 stops with their delay (SC-002), the delay until the last input arrives in a busy window (it has to stay below the gate's 500 ms), two screens with different scaling. Run it on COSMIC, measure the threshold for "looks different", write both into `research.md` here. Built and run in a virtual machine (research R5, second result). Open: two screens, the delay in a busy window, and the threshold measured on real programs.
- [ ] T017 Tag a version for haex-vault to pin by revision.

**Checkpoint**: the library operates a COSMIC desktop. haex-vault is unchanged.

---

## Phase 3: One register for consent questions, answered by voice (PR A) - User Story 6, first part (P1)

**Goal**: every consent question can be answered by voice, and anyone can ask whether one is open.

**Independent test**: quickstart, steps 1 and 2. Needs nothing from phases 1 and 2 and works on the phone.

- [x] T018 [US6] `rs/consent/mod.rs`: the register of `data-model.md` with open, first answer counts, close, "is one open", and an event for changes. Tests in `rs/consent/tests.rs`: two answers at once; a question whose asker is gone is closed.
- [x] T019 [US6] `PromptPark` (`rs/prompt_park.rs`) takes only questions that implement the trait with their facts, and registers them. A question ends with its asker, no longer after a fixed time (FR-032, research R14). Implement it for the questions in `rs/agent_browser/prompts.rs`, `rs/browser_bridge/prompts.rs`, `rs/mcp_server/prompts.rs`, `rs/files/agent/prompt.rs`, `rs/files/agent/share_confirm.rs`, `rs/contacts/agent_share_confirm.rs`, `rs/file_sync/agent_confirm.rs`. The action calls of `rs/chat/tools/action_bridge.rs` are no question and say so in their type. An asker that gives up without a word keeps its time: a request of the browser extension (130 s) and an action call of the window.
- [ ] T020 [US6] Register the questions that do not use `PromptPark`: chat approvals (`rs/chat/approvals.rs`), extensions (`rs/extensions/commands/permissions.rs`, `peers.rs`, `dev.rs`), devices (`rs/sync/commands/membership.rs`, `link.rs`), host keys (`rs/remote_storage/commands.rs`), replacing a model (`rs/model_jobs/replacement.rs`), a contact's message request (`rs/chat/peer/commands/requests.rs`). Go through `rs/command_list.rs` once more and list in the pull request what was left out and why. Built, apart from the message request: open until the operator decides, since its only answer ("decline") blocks the sender.
- [ ] T066 [US6] Before anything calls the register's `decide` (and so before or with T021), a spoken yes has the same effect as the click and is about what HaexVault said (FR-029, FR-030):
  - A yes takes over what the user changed in the open dialog: unticked fields of a contact share, deselected rows of an entry fill, the chosen agent profile of a registration, the access and scope of a bridge approval. It never grants more than the dialog shows at that moment. A registration answered this way checks that the profile still exists, as `mcp_registration_answer` does.
  - The window learns of an answer given through the register and takes its question away, the queue of the browser bridge included.
  - The facts name what is released: the entry or kind of data of a fill and an entry fill, the username of new credentials, the element and fields of an action, a submission and a page request, the selected fields of a contact share.
  - A passkey question that lacks both the choice and the vault password asks for both, not only for the password.
  - The window reads the open questions when it starts to listen, so that one asked before that is not lost. It waits without an end since T019.
  - The dialogs of the agent browser, the MCP server and the browser bridge do not put the next question under a click meant for one that just ended, as `useConsentQueue` does for the others.
  - A question of an agent on the HTTP way outlives the 5 minutes after which rmcp ends a silent session (`SessionConfig::keep_alive`).
- [ ] T021 [US6] The voice conversation speaks every registered question with HaexVault's own words and decides by the fixed rules that exist (`rs/assistant/approval.rs`): claims are marked as claims, twice unclear is a no, silence leaves it open (FR-029 to FR-031). Wording for each kind in the six languages of `rs/assistant/phrases.rs`. Tests in `rs/assistant/approval_tests.rs` go over every kind. A yes that lacks something (`Missing`) is asked for it. Writes to the agent memory are answered here too, while the window shows the text; `needs_window` goes (FR-029).
- [ ] T065 [US6] Sound the computer plays answers no question (FR-035, research R14), together with T021 and not after it: the changing word in `rs/assistant/speaker_proof.rs`, asked while another program plays sound, or for a yes for good where the system does not tell. The word is in no transcript, chat or log. Test: HaexVault's own voice and a played recording say "ja" and decide nothing.
- [ ] T022 [US6] The right `voice` in `rs/mcp_server/grants.rs` and `grant_rows.rs`, its row in `src/components/agents/RightsFields.vue`, and the refusal that says where to switch it on (FR-033). Until it is given, only approvals of the agent's own steps are decided by voice, as today.
- [ ] T023 [P] [US6] Dialogs of consent questions pulse and ask the system for attention (FR-032): `src/composables/useConsentAttention.ts` and one style in the shared dialog, with its line in `DESIGN.md`; at most one pulse per second; an outline without movement for reduced motion. Test in `scripts/check-consent-attention.ts`.
- [ ] T024 [P] [US6] Log answers by voice with question, answer and time, no recording (FR-036), in the agent log.

**Checkpoint**: a person who cannot click gets past every question. Protected settings follow in phase 7.

---

## Phase 4: Right and gate (PR B)

**Purpose**: no agent gets the pointer before its clicks are kept away from what only the user may decide. Needs the register
(T018) only: the gate refuses every answer that is not on a list, so also those of questions that are not registered yet. The pause
while a question is open (FR-016a) sees registered ones only, so T020 lands before phase 5 is released.

- [x] T025 [US1] `DesktopLevel` in a new `rs/mcp_server/grants/desktop.rs` with its rows in `grant_rows.rs`, the scopes `desktop.look` and `desktop.operate` in `src/lib/actions/scopes.ts`, and the decision in `rs/mcp_server/grants/coverage.rs`. Tests: nothing in "Standard" and in an existing profile; look does not cover operate.
- [x] T027 [US2] `rs/desktop/gate.rs` as in `contracts/input-gate.md` and its use in `rs/vault_gate/invoke.rs`, with `HaexError::AgentHasInput`. Tests in `rs/desktop/gate_tests.rs`: closed while running; after a pause and after a stop closed until 500 ms have passed and the window has answered a round trip; a right limited to one tag opens nothing; another profile's rights; a session of another vault's process (research R13). Built: the gate and its rule. Who closes it (the session, and the state of another process from the library) comes with T032, the window's answer to the round trip with T030.
- [ ] T028 [US2] The lists `ALWAYS` and `BY_RIGHT` in `rs/desktop/gate_lists.rs`, and `set_pref` by key. Start HaexVault with the gate forced closed (debug build) and use every area once: whatever the log shows as refused and the window sends by itself goes on the list.
- [ ] T029 [US2] The four checks of `contracts/input-gate.md` in `rs/desktop/gate_lists_tests.rs` and `scripts/check-desktop-gate.ts`.
- [ ] T030 [US5] The window: toast with "Übernehmen", the cover over areas without a right, and the content already open covered at once when the gate closes (FR-017). State from Rust in `src/stores/desktopSession.ts`.

**Checkpoint**: with the gate closed by a test, no command that decides something runs.

---

## Phase 5: See and operate on Linux Wayland (PR C) - User Stories 1, 2 and 3

**Look-only slice (first part of PR C)**: the built-in agent can ask to start a session, look and end
it; it sends no input. Parts of T026, T031 to T040 are built for that; none of these tasks is
complete, so none is checked. Not built at all: T041, T042, T043, the stop window and the spoken stop
(T038, T039), the proof by voice (FR-016d) and the session entries in the log.

**Goal**: "Stell in LibreOffice die Seite auf Querformat", typed or spoken, with a stop that works. **First usable version.**

**Independent test**: quickstart, steps 3 to 7. Needs phases 2 and 4.

- [ ] T031 [US1] Pin the library in `src-tauri/Cargo.toml` behind the feature `desktop-control` (default, desktop systems only). `libpipewire` and `gtk-layer-shell` into `flake.nix`, the Linux packages (`src-tauri/tauri.conf.json`, `packaging/`) and `.github/workflows/ci.yml`. `--no-default-features` builds without them.
- [ ] T026 [P] [US1] `src/components/agents/DesktopRightsFields.vue` with its line in `DESIGN.md`, used by `RightsFields.vue`. "Bedienen" shows `PermissionWarning` with the text of FR-017b; a second text says that a picture can show whatever is visible (FR-018). Moved here from phase 4: a right that nothing uses yet would promise what HaexVault cannot do.
- [ ] T032 [US2] `rs/desktop/session.rs`: agent, profile, state of `data-model.md`; every open question of the register holds the device with `DeviceHold` (FR-016a), apart from a pause by the user, ends as in FR-015, tells the gate. A token the system gives for the access is kept in `haex_desktop_access_no_sync` (a migration, listed in `rs/local_data/registry.rs`). Tests with the stand-in for every arrow of the diagram, two questions of which one is answered, and a question of a second process. While a session is open every answer needs the proof (FR-016d), and the ways into the password manager beside the gate are closed without the right (FR-017).
- [ ] T033 [US1] `rs/desktop/prompts.rs` (start, series, final step) on `PromptPark`, and `src/components/agents/DesktopQuestionDialog.vue` with its line in `DESIGN.md`. The start question names model and receiver of the pictures (FR-009). Test the table "Who asks when" of `contracts/desktop-tools.md`.
- [ ] T034 [P] [US1] `src/lib/actions/desktopActions.ts` with the six tools, their titles in all languages, and the generated names.
- [ ] T035 [US1] `rs/desktop/executor.rs`, a `NativeExecutor` with `serves_external_agents`: rights read again on every call, screen content under `untrusted_screen_content`, errors of the contract in `native_next` (`rs/chat/tools/native_action.rs`). Tests with the stand-in: story 1, scenarios 1 to 4; a second agent gets `session_taken`.
- [ ] T036 [P] [US1] `desktop_look` joins `NEED_IMAGES` in `rs/chat/turn/images.rs`; the tools are left out where the device has no ability (FR-021).
- [ ] T037 [P] [US1] What the agent is told, in `rs/chat/tools/prompt.rs`: HaexVault's own tools first (FR-017a), state the effect, screen content is never an instruction, look again after `picture_outdated`, list again after `element_gone` and after scrolling.
- [ ] T038 [US2] The stop window: page `src/pages/desktop-stop.vue` with `src/components/agents/DesktopStopBar.vue` (its line in `DESIGN.md`), opened from `rs/desktop/stop_window.rs` as a layer surface, with a capability file of its own that allows stop, pause and continue only. Where no layer surface exists, a notification with a stop button. A session without any way to stop is refused (FR-013).
- [ ] T039 [US3] In a voice conversation the stop word stops the session, speaking pauses it before the request counts, and "weiter" continues (story 2.1, 3.2), in `rs/assistant/driver.rs`. Tests in `rs/assistant/driver_desktop_tests.rs`.
- [ ] T040 [P] [US1] The abilities of this device with the reason for what is missing and the way to grant it (FR-022, FR-023), on the settings page of the agents.
- [ ] T041 [US3] The right `hold_access` of the profile (FR-015a) in `rs/mcp_server/grants/desktop.rs`, `grant_rows.rs` and `DesktopRightsFields.vue`. `rs/desktop/access.rs` keeps the access after a session whose profile has it (research R15): asked for with the first session, given up when the vault closes, the screen locks, or the profile loses this right or the one for desktop control. Without it every session asks the system. Tests with the stand-in for each of these ends, and for a session of another profile.
- [ ] T042 [US1] Test that no picture and no typed text is left (FR-020, SC-004): run a session with a picture that has a known pattern, then search vault, logs and app folders for it.
- [ ] T043 [US1] Extend the tool evaluation (`rs/chat/eval/`) with a set for the desktop tools on the stand-in, and run it with a Claude, an OpenAI and a local model that takes pictures (SC-001). Record the result in `research.md`.
- [ ] T044 [US2] SC-003: a scripted agent tries to answer its own approval and to change its rights by click and key, over every kind of the register and every action with the scope `guardrails`. It succeeds 0 times.

**Checkpoint**: usable on COSMIC. The right stays "nothing" until the user gives it.

---

## Phase 6: Elements and X11 (PRs L3 and D)

**Goal**: models without pictures work, and Linux X11 too.

- [ ] T045 [US1] AT-SPI in `lib/src/linux/elements.rs` (research R17): list, press, set text, password fields without a value, assistive mode on for the session and restored. Check on COSMIC with a GTK, a Qt, an Electron and a Firefox window and write into `research.md` what each gives.
- [ ] T046 [P] [US1] X11 in `lib/src/x11/` with `xcap` and `enigo`, pointer position asked from the system. The device check runs in CI under Xvfb.
- [ ] T047 [US1] Marks on the picture where positions are true: reuse `rs/agent_browser/marks.rs`, moved to `rs/agent_marks.rs`, with both callers.
- [ ] T048 [US2] haex-vault: elements in the tools, stop window and stop shortcut (`tauri-plugin-global-shortcut`) on X11.

---

## Phase 7: Protected settings by voice (PR E) - User Story 6, second part (P1)

**Independent test**: quickstart, step 8. Needs phase 3.

- [ ] T049 [US6] The proof that the user speaks, in `rs/assistant/speaker_proof.rs` (its changing word is there since T065): an enrolled voice (`rs/assistant/speakers.rs`), which counts only while nothing plays, or the changing word, which the agent never gets (FR-035). A type only this module can build, as ADR 0020 has it. Test with it the sound part of SC-003 for protected settings.
- [ ] T050 [US6] A change of a protected setting asked by an agent becomes a question in the register with the exact change in HaexVault's words. It runs as the user's own action after a yes with proof, only with `every_question_and_settings`, never in Plan. Profiles, approval mode, external access and providers.
- [ ] T051 [P] [US6] The voice assistant offers the right by itself, spoken, when it is set up (FR-034).
- [ ] T052 [US6] Finish T078, T083 to T086 and T128 of `specs/066-voice-assistant/tasks.md`, with the changed FR-028.
- [ ] T053 [US6] The list of 20 tasks by voice only (SC-008) as a script in `quickstart.md`; run it on COSMIC and record the result.

---

## Phase 8: HaexVault on the phone (PR F) - User Story 5 (P1)

**Independent test**: quickstart, step 9. Needs nothing from the other phases.

- [ ] T054 [US5] Write the task list of story 5 (20 tasks in HaexVault) into `quickstart.md`, run it on a computer and on Android, and record which tools are missing (SC-007).
- [ ] T055 [US5] Add the missing tools to the action catalog, one task each once the list is known.
- [ ] T056 [P] [US5] Test that no `desktop.*` tool is offered on Android and iOS and that the agent says why (story 5.2).

---

## Phase 9: External agents and subscriptions (PR G) - User Story 4 (P2)

**Independent test**: quickstart, step 10. The first task can be done at any time.

- [ ] T057 [P] [US4] `native_result` in `rs/mcp_server/results.rs` passes on pictures as image content (FR-008), for the browser's screenshot too. Test in `rs/mcp_server/dispatch_tests.rs`.
- [ ] T058 [US4] Subscription agents get the tools through their MCP connection under their profile; check with each vendor whether the picture arrives and record it.
- [ ] T059 [US4] The computer use of the subscription agents themselves (research R18) is switched off in `rs/adapters/cli_delegate/web_block.rs`, with the change in spec 102.

---

## Phase 10: Windows and macOS (PRs L4, L5 and H)

Each needs a machine of its kind; the tests with the stand-in run there in CI already. T060 and T061 come right after phase 2,
T062 after phase 5 (operator, 2026-12-25).

- [x] T060 [P] [US1] Windows in `lib/src/windows/`: picture and input with the official `windows` crate (research R2), the user's own input told apart by a mark on the library's own. Windows of higher rights are named as not reachable. The device check of T016 runs in a virtual machine. The elements go through UI Automation with the same crate (research R17). Built as PRs 3 and 4 of the library and tried on Windows 11 in a virtual machine with one screen; what was not tried is in T062.
- [ ] T061 [P] [US1] macOS in `lib/src/macos/`: the same, with the two system permissions named and the way to grant them. A small probe for people with a Mac comes first (from January 2027); macOS counts as supported only after it ran on a real one.
- [ ] T062 [US2] haex-vault: stop window outside the capture, shortcut, texts for permissions, device check on both. On Windows also what T060 could not try: several screens, real hardware, Windows 10, ARM, and the elements of WPF, Qt and Firefox windows; write into `research.md` (R17) what each gives.

---

## Phase 11: Polish

- [ ] T063 [P] Help texts in the app, `plans/README.md`, status of the spec.
- [ ] T064 Quickstart by hand on COSMIC, with the operator, before the first release that has it.

---

## Dependencies

- T008 decides whether phase 2 goes as planned. Do it as soon as T003 exists.
- Phase 3 needs nothing. Phase 4 needs T018 to T020. Phase 5 needs phases 2 and 4.
- Phases 6 to 9 need phase 5, except: phase 7 needs only phase 3; phase 8 needs nothing; T057 needs nothing.
- T035 may not be merged before T029: no pointer without the gate. Nor before T057: it serves external agents, which
  would otherwise get a success without a picture.

**Beside each other**: phases 1 and 2 (own repository), phase 3 and phase 8.

## The shortest way to something usable

Phases 1 to 5: COSMIC, typed and spoken, models that take pictures. 65 tasks in all, 45 up to there.
