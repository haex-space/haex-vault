# A remote agent host is commanded over Nostr by the devices of one vault, and is not itself a device of it

Status: proposed
Date: 2026-12-10

## Context

The operator runs Claude Code and Codex on several machines and wants to follow and steer them from the phone
(`docs/plans/2026-12-05-remote-agent-host-design.md`). Spec 114 builds the core: the protocol between a controller (a
device of the vault) and a host (the machine that runs the agents), the host's sessions and transcript, and the
controller's view of them. A machine that runs agents may have no vault at all, and a phone sleeps and changes networks
all the time. The vendors' own remote controls tie the person to one vendor's account and server, and the vault's direct
iroh connections drop whenever the phone sleeps.

## Decision

**Nostr is the transport.** Host and controller exchange sealed messages over the relays of the host's list, as the chat
does (ADR 0024). The relay stores what it is sent, so a controller that was away catches up from a sequence number. Every
message is sealed to the recipient's device key: gift wrap now, the per-device-pair ratchet of ADR 0026 before a phone
shows real agents. The sizes fit the smallest relay measured: a sealed message of at most 32 KiB (spec 114 research R6,
S1).

**The host has its own key pair and knows only the vault's public key.** It holds no vault key, no vault data and no
copy of the vault database. Its transcript lives in its own SQLite file under `<AppLocalData>/agent-host/`, a protected
kind of device-local data (spec 112), because deleting it would forget the nonces of commands that are still valid.

**The signed device list decides who may command it.** A command is accepted only from a device key on the vault's
signed device list (step 3 of the design; in spec 114 the list is configured). A sender that is not on it gets one
`notAllowed` result, then is only counted, for at most 32 such senders (spec 114 FR-009).

**A host is not a linked device.** It does not sync, cannot open the vault, and does not appear among the vault's
devices. Pairing a host gives the vault a row with the host's public key, name and relays; removing that row ends its
control.

**A start command is short-lived.** It is the one command that runs code from nothing, so it is valid for 10 minutes by
default; a host that was off longer refuses it, and the controller offers to send it again. Commands on an existing
session are valid for a day.

**A large output leaves the host only on demand, encrypted, for 24 hours.** An output of at most 3 KiB comes whole in
the result. A larger one is encrypted as an HXCF file (spec 072), uploaded to the blob server only when a controller
fetches it, and deleted by the host 24 hours after the upload (spec 114 research R13).

## Consequences

- A machine without a vault can be a host; the core is pure Rust with no Tauri, vault or chat import (`purity_tests`),
  so the headless host binary of a later step can lift it into a crate of its own.
- Relays see sealed messages, device keys, sizes and blurred times, as for the chat. They do not see which agent runs,
  what it does, or in which project.
- A phone in Doze gets nothing until the app is opened, then catches up. Without a foreground service the relay
  connection is gone seconds after the app leaves the screen (spec 114 research S5); background and waking are a separate
  spec, shared with the chat and file sync.
- Losing the host's key or its store means pairing it again; the transcript on the host is not backed up by the vault.
- Every relay of the list must accept wraps of 32 KiB; a relay that takes less silently loses the larger events and the
  controller asks for them again.

## Alternatives rejected

- **The vendors' remote controls** (`claude --remote-control`, `codex remote-control`): one account and server per
  vendor, no shared view of all machines, and the vault's device list plays no part.
- **iroh between phone and host**: drops on every sleep of the phone and has no store for the time between.
- **The host as a linked device of the vault**: it would hold the vault's keys and data on every machine that runs an
  agent, which is more than it needs to show progress and take commands.

## References

- `docs/plans/2026-12-05-remote-agent-host-design.md`
- `specs/114-remote-agent-host-core/` (spec, research R1–R13, spike notes S1–S6)
- ADR 0024 (chat over Nostr and Blossom), ADR 0026 (chat ratchet per device pair)
