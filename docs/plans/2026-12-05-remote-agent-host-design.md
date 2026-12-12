# Remote Agent Host — Controlling Claude Code and Codex on Other Machines from the Phone

**Status**: Draft design (2026-12-05), brainstormed with the operator. No spec yet; the next free spec
number is 114 (113 is taken on a local branch at the time of writing). Nothing here is built.

**Problem.** The operator codes on several machines, mostly in VS Code or a terminal with Claude Code or
Codex. Away from them, only the phone is at hand. The operator wants to see the progress of those
agents in haex-vault's chat, answer their questions, and give further instructions, including starting
new sessions, without copying any project to the phone.

**Relationship to existing documents.**

- [ADR 0005](../adr/0005-mcp-server-transport-and-agent-identity.md): the in-process MCP server reaches
  agents on the **same** machine only. It stays the way agents ask haex-vault for tools; this design is
  the opposite direction (the phone controlling agents) and needs another channel.
- [ADR 0024](../adr/0024-chat-over-nostr-and-blossom.md) and
  [ADR 0026](../adr/0026-chat-ratchet-per-device-pair.md): the transport and the per-device-pair ratchet
  this design reuses. Chat between vaults is Nostr-only by operator decision (2026-11-01); this design
  follows it.
- Spec 056 (`haex-files/1`): precedent for "own device reaches another own device, nothing is synced into
  the vault". Rejected here as a transport, kept as a model for the data flow (see 2).
- Spec 085 (link text): the model for pairing by a one-use code shown as QR code.
- Specs 007, 094 and the [autonomous delegate design](2026-09-17-autonomous-delegate-mode-design.md): the
  delegate infrastructure spawns the CLIs **isolated** (empty config directory, disposable `cwd`). This
  design deliberately does not: a remote session runs in the real project with the person's real setup
  (see 4, 6).

## 0. Non-goals

- The phone never holds a project, a clone or a transcript on disk. Transcripts stay on the host.
- The vendors' own remote control (`claude --remote-control`, `codex remote-control`) is not the basis:
  each covers one vendor, would give two different interfaces, and its path is not the operator's own
  devices. [Guessing]: the Claude variant goes through the vendor's cloud; not examined.
- Per-token live text on the phone. Version 1 sends one event per step (see 3).
- No path or command ever comes from the phone (see 5).

## 1. Architecture

```
phone (vault device)  <—— Nostr relays, sealed to device keys ——>  agent host  ——>  Claude Code / Codex
                                                                      │ local socket / named pipe
                                                                      └—— hooks of sessions started by hand
```

The **agent host** is a new Rust module, `agent_host`. It runs inside the haex-vault process of a machine
that has a vault, or as a small headless binary on a machine that has none (mixed setup, operator decision).
Both speak the same protocol. The `haex` binary itself is the whole Tauri app and links GTK and WebKit on Linux,
so it is not the headless host; the name and crate of that binary are open (spec 114, research R1).

The host holds a transcript store of its own, local to the machine, and streams to the phone. It is
**not** vault data and is never synced.

## 2. Transport: Nostr, not iroh

Operator reason: a phone enters sleep constantly and drops an iroh connection. Over Nostr the relay stores
the event; the phone asks "everything since T" when it wakes. Nothing is lost.

Honest limits, both of which stay true:

- Nostr does not wake the phone. Doze also closes the relay connection. What Nostr gives is catch-up
  without loss, not waking (see 7).
- The host still keeps the full transcript and numbers its events: relays keep events 30 days at most
  and may drop earlier.

The protocol is transport-neutral on purpose (sealed to device keys, per-session sequence number,
expiry), so iroh can be added later if a spike shows Nostr is too slow for steering a running session.

**Reuse** (spec 114, spike S6, read from the code on 2026-12-05). The wrap and seal layers
(`sync/gift_wrap.rs`, `chat/peer/wrap.rs`) carry over almost as they are. The Olm ratchet does not: its
functions take the vault's transaction type and keep their state in vault tables, so forward secrecy is not
free; its persistence has to move behind a store trait first, as its own change. The sender verification of
the chat rests on the vault's signed contact card and is new work for a host (step 3). There is no seam for
the relay connection to fake in tests. The ratchet is wanted before a phone shows real agents, because the
relay keeps sealed events for up to 30 days.

## 3. Protocol

**Envelope** (inside the seal): `sessionId`, per-session sequence number per direction, `type`, `nonce`,
`issuedAt`, `expiresAt`. The expiry is inside the envelope and checked by the host, because the outer
time of a gift wrap is blurred by up to 48 h (ADR 0024) and relays need not enforce NIP-40. Host and phone
tolerate a clock skew.

**Host to phone** (stored events): session created or ended; state changes (running, waiting for you,
done, error); one **step** event per assistant message and per tool call with a shortened result; a
question or approval with a request id.

**Phone to host** (commands): start a session (project id, agent, prompt, worktree choice), list the
sessions (so a phone that returns can find them), answer a question, send an instruction, interrupt, stop,
fetch history from sequence N, fetch a large output in chunks. Starting a session and listing travel on a
control stream without a session id; the host answers every command with a `result` on that stream. The
receiver also refuses a message whose own validity is longer than the maximum for its type.

**Validity.**

| Message                                             | Valid for                 | Why                                                                                                                                                                                                             |
| --------------------------------------------------- | ------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Events and questions (host to phone)                | 30 days (ADR 0024)        | display only                                                                                                                                                                                                    |
| Answer to a question                                | 24 h                      | bound to an open request id; a closed one is refused, so a late answer is harmless. With two devices answering, the first wins                                                                                  |
| Instruction, interrupt, stop on an existing session | 24 h                      | bound to a session; logged by the host                                                                                                                                                                          |
| **Start a session**                                 | **short, default 10 min** | the one command that runs code from nothing; a host that is off for a day must not run yesterday's start. The phone shows "not delivered, host offline" with a resend button. Configurable in the host settings |

Version 1 sends one event per step. Ephemeral partial text is a later option and needs a spike on relay
limits and an ephemeral wrapper.

## 4. Sessions and control levels

A session is addressed by `(host key, session id)`. The host mints the session id (opaque UUID); a vendor's
own id is an attribute. [Likely]: Claude Code's hook payload carries its session id; not checked for Codex.
Phone and host share **one** ratchet relationship per device pair; sessions are multiplexed inside it by
`sessionId`. Sequence numbers are per session, so catch-up is per session and a slow one does not hold the
others.

A question or approval carries session id and request id; the answer is bound to that pair.

A session description: title (first prompt, renameable), agent, project, branch, origin (VS Code, CLI,
started from the phone), level and state. The phone list puts "waiting for you" first and groups by project.

A copy made by `--bg --resume` gets its own session id and a link to the original. Two sessions in the
same project folder are flagged: they can overwrite each other's files.

**Control levels.** Verified against Claude Code 2.1.305 and Codex 0.147.0 (help output, not behaviour).

| Level          | Session                                                                                                                  | Observe                                                                    | Answer / approve           | New instruction                        | Steer while running                                            |
| -------------- | ------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------- | -------------------------- | -------------------------------------- | -------------------------------------------------------------- |
| **1 Led**      | started by the host (headless stream-json or its own Codex app-server), or a closed Claude session taken over via `--bg` | live, complete                                                             | yes                        | any time                               | yes: interrupt, stop, redirect                                 |
| **2 Attached** | started by hand in VS Code or CLI, announced by a hook                                                                   | hooks plus the transcript file (`~/.claude/projects`, `~/.codex/sessions`) | yes, via a permission hook | delivered at the next stop (stop hook) | at tool boundaries only (a hook can refuse the next tool call) |
| **3 Visible**  | no hook                                                                                                                  | read the transcript                                                        | no                         | no                                     | no                                                             |

Facts the levels rest on: `claude --bg` with `attach`, `logs`, `stop`; `claude agents --json` lists
interactive and background sessions; `--bg --resume <id>` continues a session in the background under the
same id, or starts a copy and says so; `--permission-prompt-tool` and stream-json exist. Codex has
`app-server --listen ws://|unix://`, `remote-control start|pair`, and a TUI `--remote <ADDR>` with a bearer
token.

Checked in behaviour on 2026-12-10 (spec 114 research, S2 to S4), which changes the table above:

- `--bg --resume` of a Claude session that is still open makes a copy; only a closed session continues under
  its own id. Taking over an open session from the phone is therefore a copy, linked to the original.
- The Codex extension of VS Code runs its own app-server and cannot be pointed at the host's. Codex sessions
  started in VS Code are watched from their stored threads only: no live events, no answers. Sessions the
  host starts on its own app-server are led, and the TUI attaches to them with `codex --remote`.
- A permission hook waits at least an hour when its `timeout` is set (the default ends after minutes). When
  it runs out, nothing is denied: the request falls back to the person at the machine. In VS Code the local
  dialog and the hook run side by side and the first answer wins; in a terminal the dialog is hidden while
  the hook waits, so the host's hook ends early when no phone is connected.

**Worktrees.** A session started from the phone runs in a git worktree by default
(`.worktrees/<name>`, as in this repository), which the person can switch off at start. A folder that is
not a git repository runs without one and with a notice. The host never deletes the worktree when the
session ends; the result lives there.

## 5. Security

A remote host is, in effect, code execution on the machine. The model:

1. **Who may command.** The host pins the vault's **public** key at pairing. The phone sends the current
   signed device list and any missing base lists with its commands. The host verifies the signatures, base
   hashes and carried-forward removals, then applies the vault's effective-list rule from
   `sync/device_list.rs`: highest valid generation, with the smallest hash breaking ties. It accepts only
   devices in that effective list and refuses older generations. The list verifies with the public key
   alone; the vault secret is never on the host. The host is **not** a linked device (a linked device reads
   and writes all vault data); it is its own participant with its own key pair.
2. **Default off**, switched on per machine at the machine.
3. **Project allowlist**, kept at the machine: id, allowed agents, ceiling of the permission mode, and
   optionally a limit of parallel sessions. The phone picks an id; it can never name a path or a command.
4. **No escalation from the phone.** `bypassPermissions` and the like cannot be set remotely. Approvals show
   the full tool input.
5. **Short-lived start command** (3), nonce check against replay, late messages dropped.
6. **Host log** of every command: device, time, session.
7. Relays see sealed, shortened events, device keys, sizes and blurred times, as in the chat.

**Compromised host.** An attacker can act as the host and read commands addressed to it; the attacker
cannot act as the vault.

**Revocation.** A removed phone leaves the device list; every device that changes the list sends the new
list to all paired hosts (public, signed data). Residual gap, [Certain] by construction: a host that has not
yet received the new list still accepts the old device; "block remote control" at the machine closes it
immediately. A host is given up by deleting its row in the vault and `pair --reset` at the machine.

## 6. Pairing

**Machine with a vault.** It is already on the device list. The person switches "remote control" on at the
machine; the host uses the device key; other devices find it through the list. No pairing.

**Machine without a vault** (modelled on spec 085):

1. At the machine: the host's `pair` command. The host makes its key pair and shows a code as QR code or
   link: host key, relay list and a one-use secret with a short lifetime.
2. At the phone: scan. The phone sends, sealed, the vault's public key and the current signed device list.
3. **Verification code.** Both devices compute the same short code from a hash over: host key, vault public
   key, the pairing phone's key and the one-use secret. Substitute any key and the two codes differ. The
   name of the vault or the host is a self-claim and is shown small and marked unverified. At least about
   40 bits (four words or twelve decimal digits) because the secret may have been seen with the QR code; fixed at
   implementation.
4. **Both sides confirm.** At the machine, so the host pins only a vault the person knows. At the phone, so
   a false host is not entered into the vault (it would later receive instructions and answers).
5. The vault stores the host as a synced row (host key, name, relays, paired at); every own device knows
   it afterwards.
6. One try: a mismatch or abort burns the secret; the code expires after a few minutes.

On the host: its key (file with 0600 or the OS key store), the pinned vault key, the highest list
generation seen, and the allowlist.

## 7. Notification and background (open, cross-cutting)

Notifications reuse the chat's route with a new type, "agent waiting": a question or approval, a session
done or failed, never a single step. The text is neutral ("Agent waiting for you" and the project), as the
chat's "new request" shows no content (FR-040); a setting per device can change it. Several for one session
collapse; an answer on one device clears the others (the host sends "answered"). Muting is per host and
per session.

[Certain]: the chat notifies only while the vault is open (`chat/peer/notify.rs`), and the repository has no
push infrastructure (no FCM or UnifiedPush found). A phone in Doze gets nothing today, and Nostr does not
change that.

**Decision for version 1:** the chat's route only. The foreground service ("agent watch") follows as its own
step once a spike shows it holds on the operator's phone; a push service only if neither is enough.

Measured 2026-12-10 (spec 114 research, S5, phone on USB with Doze forced): without a foreground service the app
loses the relay connection 5 seconds after it leaves the screen, Doze or not; with one, the connection held an
hour of deep Doze and events arrived in about 220 ms. A run with the phone unplugged is still to be done before
the agent watch is built.

**Cross-cutting topic, not solved here.** File sync loses its connection in Doze too. Two parts, with
different answers: _waking and catching up_ (chat, agents, small messages) needs a signal that wakes the app
briefly, then a catch-up from the relays; _long transfers_ (file sync) needs run time as well. One waking
mechanism can serve both; the work after waking differs. Platforms, [Likely] and unchecked: Android allows a
foreground service, FCM or UnifiedPush, and WorkManager; iOS allows no lasting background connection and
probably needs Apple push (APNs) and a push server of its own. This design depends only on "the app is woken
or opened, then catches up from sequence N", which it supports already. A separate spec should settle
background and waking for chat, file sync and agents together.

## 8. Failure cases

- Machine asleep or off: the phone shows "offline" with the last known state. Commands wait in the phone's
  outbox with their expiry; a start that expires is marked not delivered and can be resent.
- A relay down: the host sends to all relays of its list (spec 105), the phone reads from all.
- Duplicate or out of order: the sequence number finds gaps and drops duplicates; on a gap the phone asks
  for the range again.
- Agent process dies: the host sends "error" with the exit reason; a level 1 session can be resumed with
  `--resume`.
- An answer to a closed question: refused; the phone shows "no longer open".
- A removed device or an older list: refused and noted in the host log.

## 9. Testing

TDD. Protocol: expiry, nonce replay, sequence gaps, clock skew. Pairing: the code differs whenever any one
key is replaced; the secret is spent after one try. Security: a stale start command is refused, an older
device list is refused, a path or command from the phone is never run. Integration: a fake agent that
prints stream-json, through an in-memory relay. End to end: against the real CLIs behind a switch, with
pinned versions as in the tested-version list of spec 094.

## 10. Order of work

| Step | Content                                                                                                                                                                                                                      |
| ---- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | **Spikes:** latency and limits of the operator's relays; hook time limit and stop hook of Claude Code; behaviour of `--bg --resume`; whether the Codex extension of VS Code attaches to an app-server; background on Android |
| 1    | Protocol, envelope and session model in the host, with a fake agent                                                                                                                                                          |
| 2    | Level 1 adapters: Claude first (stream-json, `--bg`), then Codex (app-server)                                                                                                                                                |
| 3    | Pairing, allowlist, security hardening                                                                                                                                                                                       |
| 4    | Agent view on the phone and notification as in the chat                                                                                                                                                                      |
| 5    | Level 2: hooks and transcript reading for sessions started by hand                                                                                                                                                           |
| 6    | The headless host binary for machines without a vault; then the agent watch                                                                                                                                                  |

Each step is its own pull request.

## 11. Open questions

1. How much of `chat/peer/` carries over to a participant without a vault identity (2).
2. ~~Whether the Codex extension of VS Code can attach to an app-server (4).~~ No (spec 114 research S4).
3. ~~Hook time limit at level 2 (4).~~ At least an hour with `timeout` set (spec 114 research S2).
4. Background and waking on Android and iOS, together with file sync (7).
5. Length of the verification code, and whether the one-use secret is shown as words or a QR code (6).
