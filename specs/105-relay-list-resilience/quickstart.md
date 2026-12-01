# Quickstart: checking relay-list resilience

How to see that the feature works, per user story and success criterion of [spec.md](spec.md). Run everything inside the
Nix devShell, from the checkout you are testing. Details of the pieces: [data-model.md](data-model.md),
[contracts/](contracts/).

## Prerequisites

- A worktree of the branch under test with `node_modules` installed:
  `nix develop --command pnpm install --frozen-lockfile`.
- For Rust: `libclang` through the devShell and the host bridge. Run only the targets you need, with `-j 4`.

## 1. Pure logic and the dial (US2, SC-002, SC-003 in part)

```sh
nix develop --command scripts/with-nix-host-bridge.sh cargo test -j 4 --manifest-path src-tauri/Cargo.toml sync::servers
nix develop --command scripts/with-nix-host-bridge.sh cargo test -j 4 --manifest-path src-tauri/Cargo.toml sync::presence_relays
nix develop --command scripts/with-nix-host-bridge.sh cargo test -j 4 --manifest-path src-tauri/Cargo.toml sync::endpoint
```

Expected: the relay plan, the config hash vector, the grace merge and expiry, the dial address and the Nostr relay diff
pass; the two-node dial reaches a peer on any relay of a ten-relay list, with a stopped and a silent relay in it, and
a peer on a relay the dialer does not hold fails (the S5 shape, so the test would notice a change in iroh).

## 2. The user stories on the e2e rig (US1 to US3, SC-001, SC-004)

```sh
nix develop --command scripts/with-nix-host-bridge.sh pnpm test:e2e --grep relay-list-change
```

The scenario starts a local Nostr relay and a local iroh relay per list entry, three linked devices and, for each
case, the steps of the story. It names what it saw when it fails (the relay connections per relay, the path kinds, the
markers of every device).

| Case                                                                                             | Story / criterion | Expected                                                                  |
| ------------------------------------------------------------------------------------------------ | ----------------- | ------------------------------------------------------------------------- |
| B offline, A replaces the iroh list, B starts with its old list                                  | US1.1, SC-001     | A and B connect within 60 s; B applies the new list                       |
| the same with the Nostr list replaced                                                            | US1.2, SC-001     | the same                                                                  |
| the same with both lists replaced                                                                | SC-001            | the same, through the old relays kept in the grace period                 |
| B's relays {R2, R4}, A's list {R1, R2, R3}, ten runs                                             | SC-002            | 10 of 10 connect during the grace period (6 of 10 before)                 |
| list with a stopped relay, a relay that never answers and the peer's relay                       | US2, SC-003       | connects; no more than 2 s slower than without the bad entries            |
| A removes a relay, the settings show it with its end date, the person ends it, devices reconnect | US3, SC-004       | the ended relay has no connection from any device (counted on the relay)  |
| every other device applies the list                                                              | US3.3             | the grace record is gone on every device, without a person acting         |
| B offline longer than the grace period (clock moved)                                             | US1.4, FR-007     | B may not find A; the hint appears on B after 10 minutes                  |
| A replaces the iroh list while every old iroh relay is stopped                                   | R4 guard          | A has a home relay on a new relay within 90 s; B finds A through presence |
| three devices, one offline while the lists change                                                | edge case         | the returning device finds either online device and receives the new list |

## 3. The standing hint (FR-007, SC-005)

```sh
nix develop --command pnpm check:peers-lost
```

Expected: no hint within 10 minutes of the session start; no hint while any other device without a problem is online;
the hint after 10 minutes with none; no hint for a vault of one device. By hand: leave one device of two switched off
for 10 minutes; the hint appears in the devices view with the link to the server settings; adding a server there and
bringing the other device back removes it.

## 4. Type, lint and format

```sh
nix develop --command pnpm typecheck
nix develop --command pnpm lint
nix develop --command pnpm exec prettier --write <changed Markdown and JSON files>
nix develop --command pnpm lint:rust
nix develop --command pnpm generate:ts-types   # after changing exported types
```

## 5. Real devices (the plan's required check)

Loopback proves the logic, not the networks. One run with a desktop and a phone (Android) that are **not** on the same
network, with the public default relays, before the feature is called finished. Record the result in
`evidence/real-devices/README.md` (date, networks, app versions, what each step showed).

1. **Baseline.** Both devices online; they sync. Read the session log line on each: which route connected (the path
   kinds) and how long until the direct path opened.
2. **Same network.** Put both on one Wi-Fi. Read the first path kind: direct at once (spec 105 background, S11)?
3. **List change while offline.** Switch the phone off. On the desktop add a self-hosted iroh-Relay and a Nostr-Relay,
   switch the built-in ones off. Switch the phone on (old lists). It must connect within 60 s and apply the lists.
4. **Both lists, mobile data.** Repeat step 3 with the phone on mobile data.
5. **End now.** Remove a relay and end its grace period; check on the relay that no device connects to it any more.
6. **Open question.** Switch Nostr off on both (no Nostr-Relay reachable) and reconnect: does the list route alone
   bring the devices together? This answers whether Nostr presence could be reduced later; it changes nothing in this
   spec.

The checks that cannot be automated (steps 1 to 6) stay open in `tasks.md` until someone did them, as for earlier specs.
