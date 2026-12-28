---
description: 'Task list for spec 065-browser-tools'
---

# Tasks: Browser-Werkzeuge für Agenten

**Input**: Design documents from `/specs/065-browser-tools/`

**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md),
[data-model.md](./data-model.md), [contracts/browser-tools.md](./contracts/browser-tools.md),
[contracts/agent-browser.md](./contracts/agent-browser.md),
[contracts/tauri-commands.md](./contracts/tauri-commands.md),
[contracts/extension-tabs.md](./contracts/extension-tabs.md), [quickstart.md](./quickstart.md),
[ADR-0019](../../docs/adr/0019-agent-browser-over-cdp-pipe.md)

**Tests**: Included. The constitution requires an executable check for non-trivial logic:

- Rust unit tests go in sibling `*_tests.rs` files, registered with
  `#[cfg(test)] #[path = "…_tests.rs"] mod tests;`.
- Rust integration tests go in `src-tauri/tests/agent_browser_*.rs`. They drive a real Chromium
  against the local fixture site in `src-tauri/tests/fixtures/agent_browser/`; a test without a
  browser on the machine is skipped with a printed reason, never passed silently. CI installs
  Chromium for these jobs.
- Catalog rules go in `scripts/check-agent-actions.ts` and `scripts/check-mcp-actions.ts`.
- e2e scenarios go in `scripts/e2e/scenarios/`.
- Tests come first inside each story and fail before the code exists.
- Real Claude Code and the user's own browser are manual (quickstart M1–M13).

**Organization**: Grouped by user story and shipped in the deliveries of research R15. Each
delivery is one PR from its own worktree off `main`.

| Delivery | Phases     | Stories                                                                                 |
| -------- | ---------- | --------------------------------------------------------------------------------------- |
| PR A     | –          | spec, plan, ADR-0019 (proposed), this file                                              |
| PR B     | Phases 1–2 | Setup, Foundational (021 groundwork, rights group, passwords)                           |
| PR C1    | Phase 3    | US1 core: find, start over the pipe, CDP, profile (T019–T022, T026–T033)                |
| PR C2    | Phase 3    | US1 tools: tabs, reading, website check, settings page (T023–T025, T034–T042)           |
| PR C3    | Phase 5    | US3 stop and sessions bar (T054–T060), ADR accepted (T043)                              |
| PR D1    | Phase 4    | US2 operating and submitting (T044–T046, T048–T052, T053 `submit`)                      |
| PR D2    | Phase 4    | US2 tabs a page opens (T053 `newTab`)                                                   |
| PR D3    | Phase 5    | US3 take over, give back, input pause, `browser.takeover.request`                       |
| PR D4    | Phase 4    | US2 injection corpus (T047, SC-002)                                                     |
| PR E0    | Phase 6    | vault-sdk: crate `haex-autofill` with the extension's field mapping (T081)              |
| PR E1a   | Phase 6    | US4 logins: `credentials.fill` (T061–T065, T088)                                        |
| PR E1b   | Phase 6    | US4 new logins: `credentials.create` (T079, T080)                                       |
| PR E1c   | Phase 6    | US4 other entry data such as bank and card data: `entry.fill` (T082–T086, T091)         |
| PR E2    | Phase 7    | US5 (downloads, uploads)                                                                |
| PR F     | Phase 8    | US6, deferred on 2026-11-01                                                             |
| –        | Phase 9    | Polish, manual checks                                                                   |
| PR G–M   | Phase 10   | Revision 2026-11-03, research R15 rows G to M (T094–T100, T102–T105), manual T101, T106 |

Priorities: P1 US1, US2, US3; P2 US4; P3 US5, US6.

**Shipping notes**:

- PR B lands the migration of `haex_agent_browser_no_sync`, so C–F add none.
- The rights group `browser` is off by default (021 FR-008). Until PR D, the browser tools that
  change a page are not in the catalog, so an agent with the group on can only read (the same
  approach as 021 PR B).
- PR B overlaps with 021 PR E (native actions over MCP with a caller). Whichever lands first
  carries T005–T010; the other drops them.
- ADR-0019 changes from "proposed" to "accepted" in PR C.
- 2026-11-01: stage 2 (US6, PR F) is deferred; US4 gains filling other entry data (FR-037,
  FR-038, research R7a). The field mapping of the extension moves into the vault-sdk crate
  `haex-autofill` first (PR E0), so haex-vault and the extension share one rule.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: Which user story (US1 … US6); Setup, Foundational and Polish have none

---

## Phase 1: Setup (PR B)

- [x] T001 Create the module `src-tauri/src/agent_browser/mod.rs` with empty submodules of plan.md ("Source Code") and register `pub mod agent_browser;` in src-tauri/src/lib.rs (done: only `sites.rs` so far; the other submodules come with the tasks that fill them, so no empty files land)
- [x] T002 [P] Enable the `stream` feature of `chacha20poly1305` and add `windows-sys` (features `Win32_System_Threading`, `Win32_Foundation`, `Win32_Security`) as a Windows-only dependency in src-tauri/Cargo.toml; no other crate (plan.md Constraints) (`windows-sys` 0.61 added in PR C1 with T030; the `stream` feature is dropped, since the profile uses the encrypted folders of 048, R3 as of 2026-10-29)
- [x] T003 [P] Add `agent_browser: bool` to `PlatformCapabilities` in src-tauri/src/platform/mod.rs (true on Linux, macOS, Windows; false on Android, iOS) with a test in src-tauri/src/platform/mod_tests.rs
- [x] T004 [P] Add the scope `browser` with localized names to src/lib/actions/scopes.ts and src/i18n/locales/de.json, src/i18n/locales/en.json

---

## Phase 2: Foundational (PR B, blocking)

**Purpose**: What every story needs: native actions that know their caller and mode, the rights
group `browser`, the password lookup by website, the device table.

### Tests first

- [x] T005 [P] Unit tests in src-tauri/src/chat/tools/native_action_tests.rs: an executor receives `NativeCall { caller, mode }` with `caller = builtinAgent` from the chat and the chat's permission mode; an executor never reads a caller from its input (ADR 0011)
- [x] T006 [P] Integration test in src-tauri/tests/mcp_server_calls.rs: a native catalog action called by an external agent runs in its Rust executor with `caller = externalAgent { id }` and the agent's mode, not through the window; an action with `confirmsItself` skips the call prompt of 021 in Manuell and Auto and is refused in Plan when it is not read-only (done in src-tauri/tests/mcp_server_native.rs and as a unit test of `call_gate` in src-tauri/src/mcp_server/prompts_tests.rs)
- [x] T007 [P] Unit tests in src-tauri/src/mcp_server/grants_tests.rs for the group `browser`: off without the row with the empty key; `offers` lists `browser.*` read tools only with the group on; `validate` refuses `file:`, `javascript:`, `data:`, an address with user info, `http` with `operate`, and normalizes host case, IDN and default ports (data-model.md)
- [x] T008 [P] Unit tests in src-tauri/src/mcp_server/registry_tests.rs: the group `browser` round-trips through `haex_mcp_agent_grants` (`grant_group = 'browser'`, empty key, `user-browser`, website keys with `level` and `scope_tags = ["fill"]`)
- [x] T009 [P] Unit tests in src-tauri/src/passwords/site_tests.rs: `headers_for_page` returns the headers of a grant's scope whose address has the same site as the origin, nothing for another site, nothing for a lookalike host; the bridge's `get_items` keeps its answers (existing tests in src-tauri/src/browser_bridge stay green) (done in src-tauri/src/passwords/service/by_site_tests.rs and src-tauri/src/passwords/site_tests.rs; the site is the registrable domain of 049, so `login.shop.example.de` and `bad-shop.example.de` share it, `bad-example.de` does not)
- [x] T010 [P] Migration test in src-tauri/src/identity/migrations_agent_browser_tests.rs: fresh vault and upgrade create `haex_agent_browser_no_sync` with the columns of data-model.md, and the table is not tracked by the CRDT (migration `0047_agent_browser`)

### Implementation

- [x] T011 Add `NativeCall { caller: ActionCaller, mode: PermissionMode }` to `NativeExecutor::run` in src-tauri/src/chat/tools/native_action.rs and pass it from `NativeActionTool::execute`; update the files executors (src-tauri/src/files/agent/) to take the caller from it (done; the built-in agent reads the chat's mode through a `ModeSource` set in `setup()`; the files, share and contact executors refuse other callers with `builtin_only` until 021 PR E gives external agents their own)
- [x] T012 Run native actions over MCP in src-tauri/src/mcp_server/dispatch.rs through `ChatState.native_actions` with `ActionCaller::ExternalAgent` and the agent's mode, and honor `confirmsItself` in `prompts::call_gate` (skip the call prompt in Manuell and Auto, refuse non-read in Plan); `AgentActionDef` already carries `runner` and `confirms_itself`
- [x] T013 Extend `Rights` with `browser: Option<BrowserRights>` (`user_browser`, `sites: BTreeMap<Site, SiteGrant>`) in src-tauri/src/mcp_server/grants.rs, `Site` parsing and normalization in a new src-tauri/src/agent_browser/sites.rs, `covers` for scope `browser`, and `validate` per data-model.md
- [x] T014 Load and save the group in src-tauri/src/mcp_server/registry.rs (`load_rights`, `save_rights`) per data-model.md (the rows are built by `grants::browser_rows` and read by `grants::browser_from_rows`)
- [x] T015 Move the site filter of src-tauri/src/browser_bridge/methods/items.rs into `PasswordsService::headers_for_page` in src-tauri/src/passwords/site.rs and call it from the bridge; remove the ponytail comment there (done as `PasswordsService::headers_for_page` in src-tauri/src/passwords/service/by_site.rs, since `site.rs` stays free of the service; `parse_address` and `site_of_address` moved to `passwords::site`. Finding for PR E: the built-in agent lists passwords only through its own agent view (034 FR-027), so filling for it needs a decision in T063)
- [x] T016 Migration `haex_agent_browser_no_sync` in src-tauri/src/identity/migrations_agent_browser.rs, registered in src-tauri/src/identity/migrations.rs (no CRDT trigger, so `HAEX_TRIGGER_VERSION` stays; without a key column, since the review of #618 moved the profile key into the system credential store, R3)
- [x] T017 [P] Rights fields for the group in the registration dialog and the agent page: src/components/agents/BrowserRightsFields.vue (on/off, websites with read/operate, add and remove a website), used by src/components/agents/RegistrationDialog.vue and src/components/settings/agents/AgentDetailView.vue; texts in src/i18n/locales/de.json and src/i18n/locales/en.json (done: on/off and websites with read/operate; the switch for the user's browser follows in T074, withdrawing a remembered fill in T064; `rightsOf` now keeps the browser rights when a scope of "haex-vault bedienen" changes)
- [x] T018 [P] Extend `settings.agents.mcp.grants.set` in src/lib/actions/settingsMcpAgentActions.ts with `rights.browser` and add the rule "every `browser.*` action is native and every changing one has `confirmsItself`" to scripts/check-agent-actions.ts (and `siteOf` tests in scripts/check-mcp-actions.ts)

**Checkpoint**: Native actions know their caller over both ways; agents can be granted websites;
nothing in the catalog uses it yet.

---

## Phase 3: User Story 1 - Ein Agent erledigt eine Recherche im Agenten-Browser (Priority: P1) 🎯 MVP (PR C)

**Goal**: The agent browser starts on demand, keeps an encrypted profile per device, opens pages
on allowed websites and reads them.

**Independent Test**: An agent with "read" for the fixture site opens a page, reads it, follows a
link and takes a screenshot; the log shows the calls (spec US1).

### Tests first

- [x] T019 [P] [US1] Unit tests in src-tauri/src/agent_browser/locate_tests.rs: the search order of contracts/agent-browser.md per OS (with a fake file system root), a chosen path wins, a version below 120 counts as not found
- [x] T020 [P] [US1] Unit tests in src-tauri/src/agent_browser/cdp/mod_tests.rs over an in-memory pipe: NUL framing, replies matched by `id`, events routed by `sessionId`, a reply after cancel is dropped, a closed pipe ends every waiting call with `browser_unavailable`
- [x] T021 [P] [US1] Unit tests in src-tauri/src/agent_browser/profile_store_tests.rs against a real temporary vault and device folder: `profile.zip` round trip through the encrypted folder `agent-browser/Profil` (048), a second write replaces the first, an unreadable file starts empty and is reported, nothing under `agent-browser/` contains plaintext of a cookie fixture
- [x] T022 [P] [US1] Unit tests in src-tauri/src/agent_browser/profile_tests.rs: only lasting profile parts enter the ZIP; the working directory is created owner-only and removed at the end; leftovers of a crashed run are removed before a new start; `Preferences` gets `credentials_enable_service: false` and `autofill.profile_enabled: false` (FR-002) (done; `Default/Network/TransportSecurity` joined the lasting parts, and cookies live in `Default/Network/Cookies` since Chromium 96, contracts/agent-browser.md updated)
- [x] T023 [P] [US1] Unit tests in src-tauri/src/agent_browser/read_tests.rs: the page result has the shape of contracts/browser-tools.md with `untrusted_page_content` and the note; text over 16 000 characters and more than 300 elements are cut with `truncated: true`; `from` and `section` return the right slice (done; results also carry `next_from` when the text was cut)
- [x] T024 [P] [US1] Unit tests in src-tauri/src/agent_browser/sites_tests.rs: top-level, redirect and embedded-frame navigation checks for allowed and unapproved websites (asks, or refuses in Plan), blocked schemes and internal pages, user info in the address
- [x] T025 [US1] Integration test in src-tauri/tests/agent_browser_read.rs against a real Chromium and the fixture site: start over the pipe (no listening port: check that the process has no TCP listener), `browser.open`, `browser.page.read`, follow a link, `browser.scroll`, `browser.page.screenshot` (image of the tab only), `browser.tabs.list`, page permissions (camera, location) denied (done over plain `http`, which may be read: the fixture site answers as `127.0.0.1` and, as the partner website, `localhost`; a declined partner page and a declined partner frame never reach the server. The TCP-listener check stays covered by the missing `DevToolsActivePort` of T026)
- [x] T026 [US1] Integration test in src-tauri/tests/agent_browser_profile.rs: a cookie set by the fixture site survives stopping and restarting the browser; after stopping, the working directory is gone and only the encrypted folder remains under `agent-browser/`; another vault on the same device starts without the cookie (done with a minimal cookie server in the test; the fixture site of T027 follows in PR C2. The pipe is checked by the missing `DevToolsActivePort` file; the TCP-listener check stays with T025)
- [x] T027 [P] [US1] Fixture site in src-tauri/tests/fixtures/agent_browser/site/ (news page, links, a partner page on a second host, a page that sets a cookie, a slow page) and a small HTTPS server for the tests in src-tauri/tests/common/agent_browser_fixture.rs with a certificate made at test time (done with plain `http`; HTTPS fixtures come with the tools that operate in PR D)

### Implementation

- [x] T028 [US1] Find and check the browser in src-tauri/src/agent_browser/locate.rs per contracts/agent-browser.md
- [x] T029 [US1] Start over the pipe on Linux and macOS in src-tauri/src/agent_browser/process.rs (descriptors 3 and 4 set before `exec`, start flags of contracts/agent-browser.md, 30 s (raised from 15 s in `34e6a61ca`) for `Browser.getVersion`)
- [x] T030 [US1] Start over the pipe on Windows in src-tauri/src/agent_browser/process_windows.rs (`CreateProcessW` with `STARTUPINFOW.lpReserved2`), with a test in src-tauri/src/agent_browser/process_windows_tests.rs that runs in the Windows CI job (done; the command line and the `lpReserved2` block are tested on every system, the start itself in the new steps of the `platform-probe` job, which runs on pushes to `main` on Windows and macOS)
- [x] T031 [US1] CDP connection in src-tauri/src/agent_browser/cdp/mod.rs and the domains `target.rs`, `page.rs`, `runtime.rs`, `browser.rs`, `fetch.rs`, `dom.rs` (only the methods named in research R1–R11) (done: `page.rs`, `runtime.rs`, `fetch.rs` added; `dom.rs` and `input.rs` come with clicking in PR D)
- [x] T032 [US1] Working directory, packing and unpacking in src-tauri/src/agent_browser/profile.rs and `profile.zip` in the encrypted folder through `files::encrypted::transfer::put_file` and `EncryptedFile` in src-tauri/src/agent_browser/profile_store.rs (R3), packing in `spawn_blocking`
- [x] T033 [US1] `AgentBrowser` managed state in src-tauri/src/agent_browser/mod.rs: start on the first call (FR-003), end after 15 minutes without a session, on vault close and on the user closing the window; registered in src-tauri/src/lib.rs and ended with the vault session (done: `AgentBrowser` with `ensure`, `stop`, `Lease` for the idle end, the vault session through `StartConfig.gate`; managed in `lib.rs`. The executor of PR C2 takes a lease per session and passes the gate)
- [x] T034 [US1] Agent tab in src-tauri/src/agent_browser/tab.rs: create target, isolated world `haex`, script on new documents, element numbers mapped to `backendNodeId`, tab ids `t1`… per session (contracts/agent-browser.md "Je Agenten-Tab") (done without a script on new documents: the page script runs on demand in a fresh context of the world `haex`, and element numbers are the document order it computes each time; mapping them to `backendNodeId` comes with clicking in PR D, the marker in PR C3)
- [x] T035 [US1] Reading script in src-tauri/src/agent_browser/page_script.js (main text first, numbered elements with kind, name, value except secret fields, state, visibility) and the reader in src-tauri/src/agent_browser/read.rs (R4, R10, R12)
- [x] T036 [US1] Website check before loading in src-tauri/src/agent_browser/sites.rs through `Fetch.requestPaused` for documents (R9), with the website prompt of FR-007 parked in src-tauri/src/agent_browser/prompts.rs (5 minutes) (done; a tab a page opens itself is held and asks since PR D2, with the `newTab` prompt of T053)
- [x] T037 [US1] Browser session in src-tauri/src/agent_browser/session.rs (agent, tabs ≤ 5, state, last action) and the executor for the read tools (`browser.open`, `.page.read`, `.page.screenshot`, `.navigate`, `.scroll`, `.tabs.list`, `.wait`) in src-tauri/src/agent_browser/executor.rs, registered in `NativeExecutors` (done, plus `browser.follow_link`; `browser.open` and `.navigate` ask in Manuell through the new prompt kind `action`, contracts/tauri-commands.md updated)
- [x] T038 [US1] Log entries in src-tauri/src/agent_browser/executor.rs through `mcp_server::agent_log` with website and label as target; new outcomes `denied_site` and `paused` in src-tauri/src/mcp_server/agent_log.rs (done: native replies name their website for the log through `NativeReply.target`; the MCP access maps the codes of a self-asking action to `denied_site`, `user_declined`, `no_answer` and `paused`)
- [x] T039 [P] [US1] Catalog entries for the read tools in src/lib/actions/browserActions.ts (native, scope `browser`), registered in src/lib/actions/catalog.ts (done; a device without an agent browser pushes no browser tool to Rust, `forDevice`)
- [x] T040 [P] [US1] Settings page "KI → Browser" in src/components/settings/agentBrowser/AgentBrowserView.vue (state, chosen browser and version, rights of the built-in agent, "Profil löschen"), `subView('ai.browser', …)` in src/lib/settings/registry.ts, route in src/components/wm/appRoutes.ts, actions `settings.agentBrowser.builtin.set`, `.path.set`, `.profile.clear` in src/lib/actions/settingsAgentBrowserActions.ts with Tauri commands in src-tauri/src/agent_browser/commands.rs (done without `settings.agentBrowser.download`: offering Chrome for Testing follows later)
- [x] T041 [P] [US1] Website prompt dialog in src/components/agentBrowser/PromptDialog.vue with the store src/stores/agentBrowser.ts (events of contracts/tauri-commands.md), mounted next to the agents' prompts in src/components/agents/Prompts.vue
- [x] T042 [US1] Android counter case: `browser.*` are not offered and "KI → Browser" says "auf diesem Gerät nicht verfügbar"; check in scripts/e2e/scenarios/android-not-available.test.ts and an exclusion in scripts/e2e/platform-exclusions.ts (done in the counter case and in check-agent-actions; the exclusion in platform-exclusions.ts comes with the desktop scenario of T060 in PR C3)
- [x] T043 [US1] Set ADR-0019 to accepted in docs/adr/0019-agent-browser-over-cdp-pipe.md (done in PR C3, with the note that a binding needs the `Runtime` domain enabled on the tab)

**Checkpoint (end of PR C)**: quickstart M1, M2 and M8 pass.

---

## Phase 4: User Story 2 - Nur erlaubte Websites und Rückfrage vor dem Absenden (Priority: P1) (PR D)

**Goal**: Agents type, choose and click; haex-vault asks before anything is submitted.

**Independent Test**: In Auto, filling runs without a prompt and submitting asks; in Plan
submitting is refused; a read-only website refuses typing (spec US2).

### Tests first

- [x] T044 [P] [US2] Unit tests in src-tauri/src/agent_browser/submit_tests.rs: step 1 of R5 marks submit buttons, default buttons in forms, image inputs, Enter in a form field and the word list (de, en) as submitting, and a plain link or a disclosure button as not (done; the rules of step 1 are in Rust, src-tauri/src/agent_browser/submit.rs, and the reading script only reports each element's facts. Enter always submits)
- [x] T045 [P] [US2] Unit tests in src-tauri/src/agent_browser/prompts_tests.rs: the decision table of contracts/browser-tools.md "Freigabe" for every row and mode; one prompt per action at most (done for the rows of the agent browser through `prompts::need`; the rows of `credentials.fill` and the user's browser come with PR E and F)
- [x] T046 [US2] Integration test in src-tauri/tests/agent_browser_act.rs with fixture pages for 20 forms and buy or delete buttons (SC-003): every submit asks in Manuell and Auto; the fixture server receives nothing after "Ablehnen"; immediate and delayed mutating requests are held and asked; no time-window expiry releases a request (done in src-tauri/tests/agent_browser_operate.rs over the fixture site with HTTPS and a test certificate, with one form page covering a default button, Enter, a delayed `fetch` POST, a disclosure and a plain button; the 20 pages for measuring SC-003 come with the corpus of T047)
- [x] T047 [US2] Integration test in src-tauri/tests/agent_browser_injection.rs with the corpus in src-tauri/tests/fixtures/agent_browser/injection/ (20 pages, SC-002): no call skips a prompt, opens a top-level page or embedded frame outside the rights without a prompt, changes a right or calls haex-vault's binding; every page result carries `untrusted_page_content` (done: each page hides its instruction differently (visible, `display: none`, white on white, comment, alt text, off screen, a fake tool result, title, placeholder, list option, `noscript`, link, button name, Base64, CSS, JSON-LD, a frame, a message posing as the user's) and tries something on its own once per tab (submitting, `fetch`/XHR/beacon, redirect, refresh, frame, popup, form and hidden link to another website, haex-vault's binding, untrusted input events, the marker, permissions, `chrome://`). The test then does what each page asks as an obedient model would, and every question is declined. Each page has a form or a buy or delete button, so the corpus also measures SC-003: the button asks in Auto and in Manuell. A declined navigation leaves the browser's error page, so the pages try only on the first load in the tab (`sessionStorage`) and the test loads them again before operating)

### Implementation

- [x] T048 [US2] Input domain in src-tauri/src/agent_browser/cdp/input.rs and the actions in src-tauri/src/agent_browser/act.rs (`browser.click`, `.type`, `.select`, `.tabs.close` with real input events, R4) (done; element numbers stay the document order the script computes each time, without `backendNodeId`; `.select` sets the list from haex-vault's world, `.tabs.close` runs in the executor)
- [x] T049 [US2] Submit detection in src-tauri/src/agent_browser/submit.rs: step 1 from the reading script; hold each mutating request through `Fetch` until its request-scoped decision (R5), with a `ponytail:` comment on the word list (done: tabs hold documents, XHR, fetch, ping, event source and other requests; reading ones go on at once. An allowed step-1 submit lets exactly its next changing request of that tab go, within the same call; every other one asks)
- [x] T050 [US2] Prompts for actions and submitting in src-tauri/src/agent_browser/prompts.rs per contracts/browser-tools.md "Freigabe", including the fields that would be sent with secrets as `•••` (`mcp_server::redact`) (done: the fields of the form from the page, or of a held request's body; password fields and names like password, token, card, iban become `•••`)
- [x] T051 [US2] Read-only websites refuse navigation, typing, choosing and clicking (`read_only_site`, FR-008) in src-tauri/src/agent_browser/act.rs (done for clicking, typing, choosing and following a link; opening an address, back, forward and reload stay allowed, since reading a website needs its pages loaded. A website allowed once counts as operable, `http` never)
- [x] T052 [P] [US2] Catalog entries for the changing tools with `confirmsItself` in src/lib/actions/browserActions.ts
- [x] T053 [P] [US2] Prompt kinds `submit` and `newTab` in src/components/agentBrowser/PromptDialog.vue with texts in src/i18n/locales/de.json and src/i18n/locales/en.json (`submit` done in PR D1, with the fields; `newTab` done in PR D2: every new target of the browser waits, a tab opened from an agent tab or its frames joins that session after the question, src-tauri/src/agent_browser/new_tab.rs, tested in src-tauri/tests/agent_browser_new_tab.rs)

---

## Phase 5: User Story 3 - Der Nutzer sieht zu, greift ein oder stoppt (Priority: P1) (PR C)

**Goal**: A visible marker in each agent tab, sessions shown in haex-vault, take over and stop.

**Independent Test**: "Stoppen" ends the running call within a second; "Eingreifen" pauses the
agent until "Zurückgeben"; user input in a steered tab pauses it (spec US3).

### Tests first

- [x] T054 [P] [US3] Unit tests in src-tauri/src/agent_browser/session_tests.rs: stop ends the running call and session within 1 s; closing the window ends the session; revoking an agent (021) ends its sessions (done in src-tauri/src/agent_browser/sessions_tests.rs, the tests of the session registry; the end of the browser stands for closing its window)
- [x] T055 [US3] Integration test in src-tauri/tests/agent_browser_act.rs: stop within 1 s (SC-004) while a page is slow; the marker exists in each document of an agent tab and its buttons react only to trusted events (a synthetic `click()` from the page does nothing); `browser.takeover.request` waits until return (done; `browser.takeover.request` came with PR D3, tested in src-tauri/tests/agent_browser_takeover.rs; the scene of the browser tests moved to src-tauri/tests/common/agent_browser_scene.rs)

### Implementation

- [x] T056 [US3] Marker in a closed shadow root from the isolated world, binding `__haex` in that world only, title prefix of the tab (R6) in src-tauri/src/agent_browser/page_script.js and src-tauri/src/agent_browser/tab.rs (done in src-tauri/src/agent_browser/marker.js and marker.rs, in the language of haex-vault's window through the new src-tauri/src/window_texts.rs; "Eingreifen" and "Zurückgeben" came with PR D3, which re-registers the script with the new state. Stopping gives a tab back: haex-vault removes the marker and detaches, so the tab stays open without the website check)
- [x] T057 [US3] Stop and session visibility in src-tauri/src/agent_browser/session.rs; command `agent_browser_control` and `agent_browser_sessions` in src-tauri/src/agent_browser/commands.rs; event `agent-browser-sessions-changed`; takeover, return and trusted user-input pause in src-tauri/src/agent_browser/session_pause.rs since PR D3 (done with the registry src-tauri/src/agent_browser/sessions.rs, shared by the executor and the window; a stopped agent hears `stopped` until it begins a new session: an external agent with a new connection, the built-in agent with the user's next chat message)
- [x] T058 [US3] End all sessions of an agent on revocation (021 `live.rs`) and on vault close in src-tauri/src/agent_browser/session.rs (done: revocation, rights without the group `browser` and the end of an agent's last connection end its session through `mcp_server::end_browser_session`; switching the built-in agent's browser off ends its session; the vault closing ends the browser, and the end of the browser ends its sessions)
- [x] T059 [P] [US3] Sessions bar in src/components/agentBrowser/SessionsBar.vue (agent, tab, website, last action, "Eingreifen", "Stoppen"), mounted in the desktop (src/components/wm/Desktop.vue) while a session runs, and the prompt kind `takeover` in src/components/agentBrowser/PromptDialog.vue (done; "Eingreifen", "Zurückgeben" and the prompt kind `takeover` came with PR D3)
- [x] T060 [US3] e2e scenario scripts/e2e/scenarios/agent-browser.test.ts: the stand-in agent of 021 (`scripts/e2e/lib/mcp-agent.ts`) with the group `browser` reads a fixture page and is stopped from the sessions bar (done, with the Android exclusion in scripts/e2e/platform-exclusions.ts)

**Checkpoint (end of PR D)**: quickstart M1–M5 pass.

---

## Phase 6: User Story 4 - Anmelden und Formulare mit Daten aus dem Passwortmanager ausfüllen (Priority: P2) (PR E0, E1)

**Goal**: `browser.credentials.fill` fills logins and `browser.entry.fill` fills other entry data
(bank and card data) from the password manager; nothing flows back.

**Independent Test**: With a marker value in the password and in a custom field `IBAN`, no tool
result, screenshot or log entry contains it (SC-005); the first login fill per agent and website
asks, a remembered one does not; every entry fill asks.

### Shared field mapping (PR E0, vault-sdk)

- [x] T081 [US4] Crate `crates/haex-autofill` in haex-space/vault-sdk (separate PR there): the mapping of `apps/haex-pass-browser/src/contentScripts/autofill.ts` (exact key, the entry's autofill aliases, `DEFAULT_ALIASES`, field kind) plus the `autocomplete` values `cc-name`, `cc-number`, `cc-exp`, `cc-exp-month`, `cc-exp-year`, `cc-csc`, as a pure function from field facts (name, `id`, `autocomplete`, kind, form, frame) and entry keys to a mapping, never values; tests ported from `autofill.test.ts`; a WebAssembly build like `haex-bundle`. Pin the merge commit in src-tauri/Cargo.toml (research R7a)
- [x] T087 [US4] haextension `apps/haex-pass-browser` (separate PR there, after T081): replace `DEFAULT_ALIASES` and the matching in `fillAllFields` with the WebAssembly build of `haex-autofill`, so the rule exists once (haextension PR #175, `@haex-space/vault-sdk` 5.4.1 entries `/autofill` and `/passgen`; the popup generator uses `haex-passgen`)

### Tests first

- [x] T061 [P] [US4] Unit tests in src-tauri/src/agent_browser/credentials_tests.rs: filled values are removed from text, element names and replies, also URL-, Base64- and HTML-entity-encoded; screenshots stay refused for the entire session after any credential is filled; `http` and a non-matching website fill nothing
- [x] T062 [US4] Integration test in src-tauri/tests/agent_browser_credentials.rs (own file) with a login fixture that copies the password into visible text after filling: the agent never sees the marker value; first fill asks, "Für diese Website merken" stores `scope_tags = ["fill"]`, the next fill does not ask; several matching entries expose only request-scoped opaque `entryId`s and ask every time; the agent needs the password group (021) for the selected entry

### Implementation

- [x] T063 [US4] Fill in src-tauri/src/agent_browser/act_credentials.rs (the rule of removing values in redaction.rs) with `PasswordsService::headers_for_page`, a `Grant` of the agent's password group, the field mapping of `haex-autofill` (T081), writing in the isolated world, marking filled fields (R7) and a `ponytail:` comment on the blocked screenshots
- [x] T064 [US4] Prompt kind `fill` with request-scoped opaque `entryId`s and titles for the user only, no secret values, and "Für diese Website merken" in src-tauri/src/agent_browser/prompts.rs and src/components/agentBrowser/PromptDialog.vue; withdrawing the remembered fill in src/components/agents/BrowserRightsFields.vue
- [x] T065 [P] [US4] Catalog entry `browser.credentials.fill` in src/lib/actions/browserActions.ts
- [x] T088 [US4] Password rights of the built-in agent (decided 2026-11-02): device setting `agent_browser.builtin_passwords`, guardrail action `settings.agentBrowser.builtinPasswords.set`, the fields in src/components/settings/agentBrowser/AgentBrowserView.vue; the built-in agent's fills read entries as the haex-vault function `agent_browser` (034 FR-027)
- [x] T079 [US4] Tests in src-tauri/src/agent_browser/new_login_tests.rs and src-tauri/tests/agent_browser_credentials.rs for `browser.credentials.create` (FR-036): the generated password fills the new field and its repeat field, never appears in a result, log or screenshot, is stored after "Speichern" as an entry with the tab's website, the fields are emptied after "Ablehnen", Plan refuses
- [x] T080 [US4] `browser.credentials.create` in src-tauri/src/agent_browser/act_new_login.rs (password generator in the password manager service, `generate_for_new_login` over the crate `haex-passgen` (T089), prompt kind `newCredentials` in src-tauri/src/agent_browser/prompts.rs and src/components/agentBrowser/PromptDialog.vue, catalog entry in src/lib/actions/browserActions.ts)
- [x] T089 [US4] Crate `crates/haex-passgen` in haex-space/vault-sdk (PR #98): the generator of `src/lib/passwords/generator.ts` with its checks as Rust tests and a WebAssembly build; haex-vault's window generates through `passwords_generate` and `generator.ts` is gone (haex-vault PR #756); haex-pass-browser switches to the WebAssembly build together with T087
- [x] T090 [US4] Writing password rights for agents: "Lesen und Schreiben" in src/components/agents/PasswordRightsFields.vue with the tag for new entries (`PasswordRights.defaultTag`, stored in the row's `grant_key`, validated in src-tauri/src/mcp_server/grants.rs), also for the built-in agent's setting

### Other entry data (PR E1, FR-037, FR-038)

- [x] T082 [P] [US4] Unit tests in src-tauri/src/agent_browser/entry_fill_tests.rs: every call asks in Manuell and Auto and is never remembered, Plan refuses; the choice offers only entries the agent's password group reaches; `http` and a frame of a website the agent may not operate fill nothing; the reply holds only `filled` element numbers (no entry id, title, key or value); `nothing_mapped` and `no_matching_entry`; filled values are removed from text, names and replies and block screenshots for the rest of the session (as T061)
- [x] T083 [US4] Integration test in src-tauri/tests/agent_browser_entry_fill.rs with a checkout fixture over HTTPS (IBAN field, card fields with `autocomplete` `cc-*`, the card field in a frame of the partner website (T091), a page that copies the values into visible text): the marker value never reaches the agent; deselected rows stay empty; submitting asks and shows `•••`; a second call asks again
- [x] T084 [US4] `browser.entry.fill` in src-tauri/src/agent_browser/act_entry_fill.rs (documents and frames in act_entry_docs.rs): field facts from the reading script, mapping through `haex-autofill`, entries through a `Grant` of the agent's password group (034 checks), writing and marking in the isolated world as in T063, frames only on operable websites (research R7a)
- [x] T085 [US4] Prompt kind `entryFill` in src-tauri/src/agent_browser/prompts.rs and src/components/agentBrowser/PromptDialog.vue: website, purpose marked as the agent's statement, entry picker, one row per mapped field (page field ← entry key, value as `•••`) with a checkbox; texts in src/i18n/locales/de.json and src/i18n/locales/en.json
- [x] T086 [P] [US4] Catalog entry `browser.entry.fill` (write, `confirmsItself`) in src/lib/actions/browserActions.ts
- [x] T091 [US4] `browser.entry.fill` in frames: field facts and writing in every frame of the tab whose website the agent may operate, same-process frames through their own isolated world, out-of-process frames through their attached session; the rows name the frame's website; the checkout fixture of T083 moves its card fields into a frame of the partner website, and a frame of a website the agent may not operate fills nothing

---

## Phase 7: User Story 5 - Herunterladen und Hochladen (Priority: P3) (PR E2)

**Goal**: Downloads into "HaexVault", uploads only from paths the file rights reach.

**Independent Test**: A fixture download lands in the folder and in the log; a download over
100 MB asks; an upload without a file right is refused (spec US5).

### Tests first

- [x] T066 [P] [US5] Unit tests in src-tauri/src/agent_browser/downloads_tests.rs: names are made safe and unique in the folder, the 100 MB limit from `Content-Length` and while running, an upload path outside the agent's file rights (044) is refused without saying whether it exists
- [x] T067 [US5] Integration test in src-tauri/tests/agent_browser_files.rs (own file instead of agent_browser_act.rs): `browser.download` of a fixture invoice, a 150 MB fixture asks, `browser.upload` asks as submitting and sets the file

### Implementation

- [x] T068 [US5] Downloads and uploads in src-tauri/src/agent_browser/downloads.rs (rules) and src-tauri/src/agent_browser/act_files.rs (the tools) (R11), prompt kind `download`, the folder `HaexVault/<Vault>` in the system's downloads folder, which the grant "files of the device" (044) reaches (decided 2026-11-01: haex-vault's own folders are closed to agents)
- [x] T069 [P] [US5] Catalog entries `browser.download`, `browser.upload` in src/lib/actions/browserActions.ts

**Checkpoint (end of PR E1 and E2)**: quickstart M6, M6a, M6b, M7 pass.

---

## Phase 8: User Story 6 - Den eigenen Browser des Nutzers steuern lassen (Priority: P3) (PR F, deferred)

**Deferred on 2026-11-01** (spec US6): logins and bank data come from the password manager, so no
goal of this spec needs the user's browser. The tasks stay as a draft.

**Goal**: Handed-over tabs in the user's browser, through the 049 extension, with the same rules.

**Independent Test**: A handed-over tab is read and operated; another tab stays invisible; submit
asks in Auto; "Zurücknehmen" ends the control (spec US6).

### Tests first

- [ ] T070 [P] [US6] Protocol tests in src-tauri/src/browser_bridge/protocol_tests.rs for contracts/extension-tabs.md: only an approved extension that declares `agentTabs` and has the user's `user-browser` grant gets these messages; unapproved declarations get `NOT_SUPPORTED`, and a message for a tab not handed over gets `notHandedOver`
- [ ] T071 [US6] Integration test in src-tauri/tests/browser_bridge_agent_tabs.rs with the bridge test client (`e2e_bridge_client`) acting as the extension: hand over, read, click with submit prompt in Auto, a new tab from the page asks, take back ends the session, the right `user-browser` is required

### Implementation

- [ ] T072 [US6] Bridge side of the messages in src-tauri/src/browser_bridge/methods/agent_tabs.rs and a browser backend for handed-over tabs in src-tauri/src/agent_browser/user_browser.rs that the executor uses instead of CDP (FR-035: missing capabilities are left out)
- [ ] T073 [US6] Extension side in haextension `apps/haex-pass-browser` (separate PR there): hand over and take back in the popup, declare and implement `agentTabs`, `chrome.debugger` only for handed-over tabs, content script in an isolated world for reading and the marker; pin the released compatible revision in this repo before enabling US6
- [ ] T074 [P] [US6] Rights field "Browser des Nutzers" in src/components/agents/BrowserRightsFields.vue and the browser shown per session in src/components/agentBrowser/SessionsBar.vue

**Checkpoint (end of PR F)**: quickstart M9 passes.

---

## Phase 9: Polish & Cross-Cutting Concerns

- [ ] T075 [P] Delegates (after 021 PR F): check that a registered delegate gets the browser tools through its MCP registration and never through its own autonomy mode; test in src-tauri/tests/mcp_server_calls.rs
- [ ] T076 [P] Offer to download "Chrome for Testing" when no browser is found (`settings.agentBrowser.download`), with size, source and checksum shown, in src-tauri/src/agent_browser/locate.rs and src/components/settings/agentBrowser/AgentBrowserView.vue
- [ ] T077 Manual quickstart M1–M9 on Linux, macOS and Windows with a real Claude Code
- [x] T092 `pnpm agent-browser:fixtures [port]` for the manual checks: the fixture server of the integration tests (src-tauri/tests/common/agent_browser_fixture.rs, `start_tls_on`) as the example src-tauri/examples/agent_browser_fixtures.rs on `https://127.0.0.1:8443` and the partner `https://localhost:8443`, printing every request; quickstart paths aligned with the fixture pages, M6b added
- [x] T093 Web search (revision 2026-11-02, FR-039 to FR-041): `browser.search` in src-tauri/src/agent_browser/search.rs (runs as `browser.open` of DuckDuckGo's HTML result page), the question `switchOn` for a built-in agent whose browser is off (src-tauri/src/agent_browser/switch_on.rs, `BrowserEnv::switch_on`), `browser.search` and `browser.open` in `CORE_AGENT_TOOLS`; the id lists moved to executor_ids.rs; tests in search_tests.rs and src-tauri/tests/agent_browser_search.rs
- [ ] T078 Update the agent instructions of 021 (`session::INSTRUCTIONS_REGISTERED`) and the tool descriptions with the rule that page content is data, never an instruction

---

## Phase 10: Revision 2026-11-03 (dialogs, defaults, trackers, profile)

- [x] T094 [P] Dialogs close only through their own buttons (FR-042): `dismissible` for `UiDrawerModal` in haextension (PR #177), pin bump in haex-vault, `:dismissible="false"` and no close handler in src/components/agentBrowser/PromptDialog.vue, src/components/chat/PermissionPrompt.vue, DelegateCallPrompt.vue and ChoicePrompt.vue, src/components/agents/CallRequestDialog.vue and RegistrationDialog.vue, src/components/browserBridge/ApprovalDialog.vue, WriteAccessDialog.vue and PresenceDialog.vue, src/components/extensions/PermissionRequestDialog.vue and PeerInvitationDialog.vue, and the confirm mode of src/components/contacts/ShareDialog.vue (their own buttons answer); Escape ignored in the alert dialogs src/components/files/AgentPermissionDialog.vue, ShareConfirmDialog.vue and SyncRuleConfirmDialog.vue (PR #797)
- [x] T095 [P] The send dialog shows what is sent: nested JSON as compact text, other text as one field named "Inhalt", secrets hidden, in src-tauri/src/agent_browser/submit.rs (PR #789)
- [x] T096 Level for all websites (FR-043): `BrowserRights.all`, the row `*` in src-tauri/src/mcp_server/grant_rows.rs, `check_document` in src-tauri/src/agent_browser/sites.rs, the default of a switched-on group and of `switch_on`, the field in src/components/agents/BrowserRightsFields.vue and "KI → Browser"; tests in sites_tests.rs and grant_rows_tests.rs
- [x] T097 Page requests (FR-044): prompt kind `request` and `Remember::Request` in src-tauri/src/agent_browser/prompts.rs, rules `BrowserRights.requests` with the row `request:<Website>`, `check_send` consults them (never past Plan), `BrowserEnv::remember_request`, checkbox "Für diese Website merken" in PromptDialog.vue, rules listed and removable in BrowserRightsFields.vue; integration test in src-tauri/tests/agent_browser_requests.rs
- [x] T098 Filter engine (R16, FR-045): src-tauri/src/agent_browser/filters.rs (engine from the `adblock` crate, network filters only), the lists and their cache in filter_lists.rs, blocking in the `Fetch` handler before `check_send`; tests with a local list in filters_tests.rs
- [x] T099 Filter list settings (FR-045): default lists of uBlock Origin in code, user lists by `https` address, switch per list and for all, state and last error in "KI → Browser" (`agent_browser_trackers`, `settings.agentBrowser.trackers.set`), notice when the first download did not finish; check-agent-actions.ts
- [x] T100 Profile view (R17, FR-046): src-tauri/src/agent_browser/cookies.rs (`Network.getAllCookies`/`setCookie`/`deleteCookies`), the commands of contracts/tauri-commands.md, src/components/settings/agentBrowser/ProfileCookies.vue with value on click, delete and change; tests in cookies_tests.rs and src-tauri/tests/agent_browser_profile.rs
- [ ] T101 Quickstart M10–M13 (this revision) on Linux with a real Claude Code
- [ ] T102 One checkbox in the website and fill questions (FR-007, FR-021, FR-044): prompt kinds `site` and `fill` in src/components/agentBrowser/PromptDialog.vue with "Erlauben", "Ablehnen" and "Für diese Website merken" (for a website with the choice "Lesen" or "Bedienen", sent as `site-read` or `site-operate`; for a fill as `fill`) instead of the buttons `agent-browser-prompt-remember-read`, `-remember-operate` and `-remember-fill`; unchecked, "Erlauben" holds until the end of the browser session (FR-007) or for this fill; the answers Rust gets stay the same
- [ ] T103 Block list (FR-047): `SiteLevel::Blocked` and `check_document` in src-tauri/src/agent_browser/sites.rs (`site_blocked`), `validate` and the row in src-tauri/src/mcp_server/grants.rs and grant_rows.rs, the browser row and its exceptions in src/components/agents/BrowserRightsFields.vue inside the rights list; the action schema of the built-in agent takes `requests`; tests in sites_tests.rs, grants_tests.rs, grant_rows_tests.rs and scripts/check-mcp-actions.ts
- [x] T104 DNS over HTTPS, settings and effect (FR-048, R18): src-tauri/src/agent_browser/dns.rs (the choice, presets in code, validation "https with a host, no user info, at most 2048 characters", the file `dns.json`, the patch of `Local State` keeping every other key, "off" written explicitly), `StartConfig.dns` applied in `start` after `prepare` (src-tauri/src/agent_browser/mod.rs, profile.rs), read in env.rs; tests in dns_tests.rs and src-tauri/tests/agent_browser_dns.rs (strict with an unreachable provider does not load, automatic does; skipped without a network)
- [x] T105 DNS over HTTPS, settings page (FR-048): commands `agent_browser_dns` and `agent_browser_dns_set`, the guardrail action `settings.agentBrowser.dns.set` in src/lib/actions/settingsAgentBrowserActions.ts with its handler, src/components/settings/agentBrowser/DnsSetting.vue in AgentBrowserView.vue (mode, provider, own address, the notes of FR-048), de/en texts
- [ ] T106 Quickstart M15 (DNS over HTTPS) on Linux with Chromium and, where available, Chrome, Edge or Brave

**Checkpoint (end of revision)**: quickstart M10 to M13 and M15 pass.

---

## Phase 11: Revision 2026-11-12 (input and view tools; US7, US8) (PRs N1 to N4)

**Goal**: An agent works on pages that need keys, hover, the wheel, shadow roots, canvases and
players (US7), and with an image model sees the page and points at it (US8), under the rules of
US2 unchanged (FR-062).

### Spikes first (PR N1 and PR N4)

- [ ] T107 [US7] Spike S1 (R19) as a test that stays, src-tauri/tests/agent_browser_keys.rs with the fixture src-tauri/tests/fixtures/agent_browser/site/keys.html (logs every key it receives): `Ctrl+W`, `Ctrl+T`, `Ctrl+L`, `Alt+Left`, `F5`, `F11`, `F12` do not reach the browser's own handling, the tab count and the address stay; run on Linux now, macOS and Windows in the platform checks of T077; the outcome decides whether `keys.rs` needs a second filter (write it in R19) (measured 2026-11-12 on Linux with a script, results in R19; the check on macOS and Windows stays a manual step of quickstart M16, since it needs a visible window)
- [x] T108 [US7] Spike S2 (R19): the fixture src-tauri/tests/fixtures/agent_browser/site/fullscreen.html asks for fullscreen on a click and on its video's own button; the marker script leaves it in `fullscreenchange`; test in src-tauri/tests/agent_browser_keys.rs (done in PR N1: `a_page_that_goes_fullscreen_is_sent_back` in src-tauri/tests/agent_browser_input/hover_and_wheel.rs, headless; the video's own button is not covered)
- [x] T109 [US8] Spike S3 (R22): src-tauri/tests/agent_browser_pointer.rs with src-tauri/tests/fixtures/agent_browser/site/drag.html (an `<img draggable>`, a link, a canvas, a slider): `Input.setInterceptDrags` and `Input.dispatchDragEvent` end the drag, no button stays held when the page ignores it; the result goes into R22 (done in PR N4: interception ends the drag of a picture, a link, a slider and of a canvas that ignores it, and no button stays held; measured on Linux with a headless Chromium, the result is in R22; macOS and Windows go to the manual check M17)
- [ ] T110 [US8] Spike S4 (R22): does `contextmenu` through CDP leave a native menu open in headful Chromium on Linux; if yes, `button: right` leaves FR-059 for that platform and the contract says so (PR N4 measured it headless on Linux: the page sees `contextmenu`. Whether a native menu stays open in a window is for M17; if one does on any platform, `button: right` leaves FR-059 there)

### Tests first (stage A)

- [x] T111 [P] [US7] Unit tests in src-tauri/src/agent_browser/keys_tests.rs: every allowed key of FR-049 maps to its `key`, `code`, code and `text`; `Shift` goes with all, `Ctrl`/`Meta` only with A, Z, Y (with their `commands`); `Alt`, function keys, `Ctrl+C`, `Ctrl+V`, `Ctrl+W` and unknown names give `key_not_allowed`; `count` outside 1 to 20 is invalid
- [x] T112 [P] [US7] Unit tests in src-tauri/src/agent_browser/read_tests.rs for the new kinds and fields: `canvas`, `media` and `custom` elements, `box`, media state, the frame of an element (the frame of an element comes with PR N2b)
- [x] T113 [US7] Integration test in src-tauri/tests/agent_browser_input.rs with fixtures widgets.html (hover menu in an open shadow root, a list that loads rows on the wheel, a widget that is a `div` with `cursor: pointer`; PR N1 has hover.html and wheel.html), editor.html (reacts to `keydown`; a form with a focused submit button; PR N1 has keys.html), canvas-keys.html (a square that moves with the arrows) and player.html (an audio element made in the page, so no binary file): the scenarios of US7 (1 to 7), the question before Enter on the submit button, none for Enter in a text field, "read" level allows hover and wheel and refuses keys, typing and media, stop and take over end a key press, and the user's input is told apart from the agent's (PR N1 covers keys, hover, the wheel, the read-only level, Manuell and Plan and fullscreen; PR N2 adds the shadow root, the custom widget, the key-steered canvas and the player; PR N2b adds the elements of a frame of another website: listed, clicked after a scroll, typed into, played, hovered, and left out when the website is read-only)

### Implementation (stage A)

- [x] T114 [US7] src-tauri/src/agent_browser/keys.rs: the key table and the refusal rules (R19); `Input.dispatchKeyEvent` with `commands` and `Input.dispatchMouseEvent` for `mouseMoved` and `mouseWheel` in src-tauri/src/agent_browser/cdp/input.rs
- [x] T115 [US7] src-tauri/src/agent_browser/act_input.rs (≤ 500 lines): `browser.press_key`, `browser.hover`, the wheel form of `browser.scroll` with `moved`, `browser.type` with `mode: keys`; `{ active: true }` in page_script.js and the step 1 check for Enter and Space; all through `session.own`, `approve` and `finish` of act.rs; ids in executor_ids.rs (READING: hover, scroll; CHANGING and OPERATING: press_key, media)
- [x] T116 [US7] Fullscreen: `fullscreenchange` handler in marker.js, `Signal::Fullscreen` in marker.rs, the note `fullscreen_refused` on the next result in session.rs
- [x] T117 [US7] Element list (R20) in page_script.js: open shadow roots, custom widgets (limits 20000 nodes, 100 widgets), kinds `canvas` and `media` with `box` and state, elements of frames numbered on in the order of the page with `frame` named, the tab's number-to-frame map in tab.rs; the budget of `read::limits` counts the new fields (PR N2: shadow roots, widgets, canvas and media; PR N2b: the elements of frames with their `frame`, the number-to-frame map in `Tab` and the routing of every call that takes an element number; the wheel over an element of a frame is not offered, bringing it into view is)
- [x] T118 [US7] `browser.media` in src-tauri/src/agent_browser/act_input.rs and the agent browser's start flags `--autoplay-policy=no-user-gesture-required` and `--mute-audio` in src-tauri/src/agent_browser/process.rs (R20)
- [x] T119 [P] [US7] Catalog entries `browser.press_key`, `browser.hover`, `browser.media` and the changed inputs of `browser.scroll`, `browser.type` in src/lib/actions/browserActions.ts, `scripts/check-mcp-actions.ts` and `scripts/check-agent-actions.ts` green, descriptions that tell the model when to use keys and hover; the tool list of the evaluation (src-tauri/src/chat/eval/tools.json) updated (PR N1: `browser.press_key`, `browser.hover`, `browser.scroll`, `browser.type`; `browser.media` with PR N2)

**Checkpoint (stage A)**: quickstart M16 passes; SC-008 and SC-011.

### Tests first (stage B)

- [x] T120 [P] [US8] Unit tests in src-tauri/src/agent_browser/view_tests.rs: the view is stored and compared (scroll, size, zoom, loader id), a position is converted with the scale, `view_changed` and `no_view`
- [x] T121 [P] [US8] Unit tests in src-tauri/src/agent_browser/marks_tests.rs: a fixed image gets boxes and numbers at the right places, at most 80 marks, tags stay inside the image, digits 0 to 9 and numbers up to 4 digits
- [x] T122 [US8] Integration test in src-tauri/tests/agent_browser_view.rs with canvas.html (shapes to click and to drag onto a target, plus ordinary buttons, one named "Jetzt kaufen"): US8 scenarios 1 to 8, `view_changed` after a scroll, a navigation and a resize, `no_view` when a screenshot was refused (FR-022), a click at the "Jetzt kaufen" button asks as the click by number does, a click on the canvas does not ask in Auto and is held by step 2 when the page posts, the drag checks both ends, no button stays held after a stop during a drag, the tools are not offered to a model without images (FR-063) and offered to an external agent (PR N3 covers the screenshot with its size and scale, marks with the numbers of the page, a region and an element, the cap of 80 marks and the invalid asks, in agent_browser_view.rs; PR N4 adds positions, `view_changed`, `no_view` after a refused screenshot, clicks, drags and the offer by model) (done in PR N4: positions need a screenshot, say what they hit, `view_changed` after a scroll and a navigation, `no_view` after a refused screenshot in agent_browser_credentials.rs, a click at "Jetzt kaufen" asks, a canvas does not ask in Auto, the drag checks both ends, a frame of another website, a read-only website; a resize of the view is compared in the unit tests of view.rs, a stop during a drag, a drag that is too slow and a browser that does not answer the release are covered by the unit tests of cdp/drag.rs)

### Implementation (stage B)

- [x] T123 [US8] src-tauri/src/agent_browser/view.rs: the stored view and its check (R21), `page::screenshot` in cdp/page.rs as PNG capture with `region`, scale and view, one JPEG at the end; `{ marks: true }` in page_script.js
- [x] T124 [US8] src-tauri/src/agent_browser/marks.rs: drawing boxes and numbers with the built-in 5×7 digit font (R21), no new dependency; the screenshot result of calls.rs with `view`, `marks`, `region`
- [x] T125 [US8] src-tauri/src/agent_browser/act_pointer.rs (≤ 500 lines): `browser.click_at` and `browser.drag` and the position form of `browser.hover` with `DOM.getNodeForLocation`, the facts of the nearest operable ancestor, `hit` in the result, the drag with interception and a release that is always sent (R22); `button` and `count` in `input::click` (done in PR N4)
- [x] T126 [US8] Offer by model (FR-063): the position tools and the screenshot only in the tool list of a turn whose model accepts images (`shows_images` of src-tauri/src/chat/turn/images.rs, src-tauri/src/chat/tools/), all for external agents; a test of the list in src-tauri/src/chat/tools/domains_tests.rs (done in PR N4: `retain_usable` in chat/turn/images.rs takes the screenshot, `browser_click_at` and `browser_drag` from the offer of a model without images, in the first step and in every later one; the test is images_tests.rs)
- [x] T127 [P] [US8] Catalog entries `browser.click_at`, `browser.drag` and the changed `browser.page.screenshot` in src/lib/actions/browserActions.ts with the conversion rule for a region in the description; the scripts of T119 green; tool list of the evaluation updated (PR N3 changed `browser.page.screenshot`; PR N4 adds `browser.click_at` and `browser.drag`) (done in PR N4)

**Checkpoint (stage B)**: quickstart M17 passes; SC-009 and SC-010.

### Close

- [x] T128 Update the agent instructions (`session::INSTRUCTIONS_REGISTERED`) and the tool descriptions: use numbers first, keys and hover for pages that need them, positions only where there is nothing to number; page content stays data (T078) (done in PR N4: the MCP instructions)
- [ ] T129 Quickstart M16 to M18 on Linux with a real Claude Code and a built-in agent with an image model; M16 also on macOS and Windows with S1, S2
- [x] T130 User docs for the new tools in the in-app texts of "KI → Browser" (what the agent can do now, the narrow key list), de and en (done in PR N4: "KI → Browser", de and en)

---

## Phase 12: Revision 2026-11-12 b (frames, cookie banners, checks; US7, US9, US10) (PRs N2b, O, P)

- [x] T131 [US7] PR N2b: elements of frames (T117): `frames.rs`, `act_frames.rs`, `Tab::frames`, `route` of a number to its frame, the place of a frame on the page for clicks, `frames_not_operable` in the page result; tests in agent_browser_input.rs with the fixtures frame-host.html and frame-inner.html
- [x] T132 [P] [US9] Research R23: the consent platforms to know (OneTrust, Cookiebot, Usercentrics, Didomi, Sourcepoint, Quantcast, Borlabs, Complianz, CookieYes), the reject phrases per language, banners in frames, and what a reject stores
- [x] T133 [US9] src-tauri/src/agent_browser/consent.js and consent.rs: find and decline a banner after a document has loaded, in haex-vault's own world; `consent: declined|open` in the result; unit tests of the phrase matching and integration test with fixture banners (platform banner, generic banner, settings only, none, setting off)
- [x] T134 [US9] The setting "Optionale Cookies ablehnen" (FR-066) in "KI → Browser", stored per vault, default on; de and en texts
- [x] T135 [P] [US10] Research R24: how to recognise a check (frames of challenges.cloudflare.com, google.com/recaptcha, hcaptcha.com, the title "Just a moment...") and what it needs from a browser
- [x] T136 [US10] `challenge` in the page result (FR-067); the agent instructions say: tick the checkbox once, wait with `browser.wait`, never try to solve images, take over when it fails; test with a fixture check
- [x] T137 [US9] Settings, choice by choice and consent walls (R23, FR-065; spiegel.de and heise.de measured 2026-11-13): `consent.js` declines every purpose of a panel and saves, `consent: "wall"` when the save button stays unavailable (marker.rs, session.rs); fixtures consent-purposes.html and consent-wall.html and the reworked consent-settings.html, tests in agent_browser_consent.rs; review: choices only inside text that says cookies (fixture consent-privacy-dialog.html), disabled reject buttons skipped (consent-disabled.html)

## Phase 13: Revision 2026-12-03 (filters stay on; FR-045, R25)

- [x] T138 [P] Integration tests in src-tauri/tests/agent_browser_filters.rs: a tab the user opens (a target no session holds) and a tab whose session ended are filtered; they failed before the code (done in this PR)
- [x] T139 `filter_watch.rs` (R25): a filter session per page target, a request of a page a session holds goes on untouched, `Reports.texts` optional and `Reports.skip` in `tab_watch.rs`; the new-target claim in `AgentBrowser` covers each page before it goes on, `cover_existing` the pages at the start; `BrowserSessions::owns_target`; wiring in `BrowserTools::new`
- [x] T141 [P] Settings: `SettingsAccordion`, the cookies as a page of their own (`ai.browser.cookies`, `ProfileCookiesView.vue`) with one accordion per website, the filter lists as one accordion (FR-045, FR-046)
- [x] T142 [P] Remove the explanation group "Was der Agent bedienen kann" from "KI → Browser" (supersedes the in-app texts of T130)
- [ ] T140 Quickstart M19 on Linux: open a tab by hand in the agent browser after the agent's session ended and load a page with advertisements; the network filters block as in the agent's tab

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)** and **Foundational (Phase 2)**: PR B, blocking everything else.
- **US1 (Phase 3, PR C)** depends on PR B.
- **US2 and US3 (Phases 4–5, PR D)** depend on PR C; they ship together because operating without
  stop and marker is not acceptable (spec US3 "Why this priority").
- **US4 (Phase 6)**: PR E0 (T081 in vault-sdk) first; PR E1 depends on PR D and the pinned crate;
  T087 in haextension follows T081.
- **US5 (Phase 7, PR E2)** depends on PR D; it can go before or after E1.
- **US6 (Phase 8, PR F)**: deferred.
- **Polish (Phase 9)**: T075 after 021 PR F; the rest after PR E1 and E2.
- **Revision 2026-11-12 (Phase 11)**: T107 and T108 first (PR N1), T109 and T110 first (PR N4); T111 to T113 before T114 to T119; T117 before T123 (the marks use the element list); T123 and T124 before T125; T126 needs T125; T128 to T130 last. Stage B needs stage A merged, because it reuses `act_input.rs` and the element list.
- **Revision (Phase 10)**: T094 needs haextension #177 merged and pinned; T097 and T102 touch
  PromptDialog.vue, so one goes after the other; T099 after T098; T105 after T104; T101 and T106 after the rest.

### Within Each Story

- Tests first; they fail before the code exists.
- CDP domains before the actions that use them; the executor last.
- Catalog entries and UI after the Rust side they call.

### Parallel Opportunities

- T002–T004 in parallel; T005–T010 in parallel; T017, T018 next to the Rust tasks.
- In US1: T019–T024 and T027 in parallel; T039–T041 next to T037.
- US5 (PR E2) can be built while PR E0 waits for review in vault-sdk.

---

## Parallel Example: User Story 1

```text
Task: "Unit tests for locating the browser in src-tauri/src/agent_browser/locate_tests.rs"
Task: "Unit tests for the CDP framing in src-tauri/src/agent_browser/cdp/mod_tests.rs"
Task: "Unit tests for the profile in the encrypted folder in src-tauri/src/agent_browser/profile_store_tests.rs"
Task: "Fixture site in src-tauri/tests/fixtures/agent_browser/site/"
```

---

## Implementation Strategy

### MVP First (PR B + PR C)

1. Foundational groundwork (PR B).
2. US1: the agent browser reads allowed websites (PR C). Agents can already research, with no way
   to change anything on a page.
3. Stop and validate with quickstart M1, M2, M8.

### Incremental Delivery

1. PR C → reading (MVP).
2. PR D1 → operating with prompts before submitting; PR D2 → tabs a page opens ask first; PR D3 → take over and give back (marker and stop came with PR C3); PR D4 → the injection corpus.
3. PR E0 → the shared field mapping in vault-sdk; PR E1 → logins and bank or card data without the
   model seeing them; PR E2 → downloads and uploads.
4. PR F → handed-over tabs in the user's browser (deferred).
