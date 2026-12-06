# Quickstart: Remote agent host core

How to see the host core work once it is built. There is no phone and no real agent in this spec; the harness plays both.

## The checks

Cargo needs the host bridge inside the devShell (the project's tooling rule). `--no-default-features` leaves out llama.cpp and the voice stack, which this module does not need; CI runs both feature sets:

```text
nix develop --command scripts/with-nix-host-bridge.sh cargo test --manifest-path src-tauri/Cargo.toml --no-default-features --lib agent_host
```

Parts, by name filter:

```text
agent_host::protocol    # envelope, validity table, sequence rules, limits
agent_host::host        # store, sessions, requests, commands, outbox
agent_host::controller  # the view: duplicates, gaps, catch-up
agent_host::host::commands_matrix   # the 30-case matrix of SC-003
agent_host::randomised  # 1,000 runs against a misbehaving relay (SC-001)
agent_host::purity      # no tauri, vault or chat import in protocol, host, controller
```

A randomised run that fails prints its seed. Repeat it:

```text
AGENT_HOST_SEED=<seed> nix develop --command scripts/with-nix-host-bridge.sh cargo test --manifest-path src-tauri/Cargo.toml --no-default-features --lib agent_host::randomised
```

## What to look at by hand

The harness is a test; a short scenario shows the behaviour end to end.

1. Start a host with a fake agent that takes 20 steps, asks one question after step 8, and a controller. Everything arrives in order.
2. Answer the question while the controller is online. The agent continues; a second answer is refused `alreadyAnswered`.
3. Take the controller offline for steps 9 to 15, let the relay drop and duplicate. Bring it back. `list` shows the session;
   compare its latest sequence with the controller view, then `history` after the last event it holds returns exactly the missing ones.
4. Move the manual clock 13 minutes and send the same `start`. It is refused `expired` (beyond the 10-minute validity plus
   2-minute skew tolerance); with a new nonce and time it starts.
5. Restart the host in the middle of a session. The transcript is whole, the session ends `error` with `hostRestarted`, and the
   next event has the next number.
6. Run the runnable scenario directly:

```text
nix develop --command scripts/with-nix-host-bridge.sh cargo test --manifest-path src-tauri/Cargo.toml --no-default-features --lib agent_host::testing::quickstart
```

7. Run a session with the relay offline from the start. It finishes, the transcript is complete, and the controller catches
   up when the relay returns.

## The spikes

S1 to S5 are run by the operator on their own setup (relays, Claude Code, Codex, VS Code, an Android phone), each on its own
branch `spike/114-<n>`; the note goes into [research.md](research.md). S6 is done.

## Prettier

Markdown and JSON of this spec are formatted by the repository's Prettier before a commit:

```text
nix develop --command pnpm exec prettier --write specs/114-remote-agent-host-core
```
