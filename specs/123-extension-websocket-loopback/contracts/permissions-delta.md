# Contract: permission delta

Written into `specs/017-extension-host/contracts/permissions.md` (§Address classes and WebSockets) by delivery G, as a new action, three target forms and a
new scope rule. The data model has the grammar; this file has the behaviour.

## Table rows

| Kind  | Actions                         | Target                                                                                              | Match                                                                                    | Scope remembered                                                  |
| ----- | ------------------------------- | --------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `web` | HTTP method, `*`, **`connect`** | `*`, `schema://host[:port]/path*`, `*.domain`, domain, **`loopback+…`, `lan+…`, port `*` on those** | as before for a name; the class must equal the class of the address the host connects to | vault-wide for `Public`; **this device for `loopback` and `lan`** |

- `connect` is named on its own: the action `*` does not include it.
- `ws`/`wss` targets are the `http`/`https` targets.

## Evaluation (added to §Auswertung)

1. A name that no grant of any class covers (host, port, path, action) is not resolved: the question comes first. Then
   the host resolves the name (or reads the literal; `localhost` and `*.localhost` are not resolved), classifies the address it would connect to, and keeps only the
   addresses of classes some grant of the extension covers (`Public` for a `Public` grant, `Loopback` for a loopback
   grant, `LocalNetwork` for a `lan` grant). No address left: refused, or a question when no grant exists.
2. A loopback address on a port the host listens on (and a local-network address on a port a host listener bound to a
   non-loopback address) is refused whatever the grant (FR-015), before the question.
3. Redirects: steps 1 and 2 for each target.
4. The decision is then the existing one: a denial wins over a grant, a grant over "ask".

## Question (added to §Anfrage zur Laufzeit)

- For a request whose address is `Loopback` or `LocalNetwork` and has no grant of that class, the question's target is
  written with the class marker and the origin (`loopback+http://x:3791/*`, `lan+https://nas.local/*`), so the
  answer stored is a class grant. `details.addressClass` is `loopback` or `localNetwork`.
- The event carries `deviceScoped: true` and `addressClass`; the dialog shows `PermissionWarning`
  (`caution` for one port, `danger` for all ports), the warning triangle, and for a plain `http` target the hint that the
  connection is not encrypted (a socket is matched as `http`, so a `ws://` target arrives as `http://` and the question
  cannot tell them apart).
- `extension_permissions_check_web` classifies a target by its literal or name rule (no lookup, no network) before it
  decides, so a `*` grant reports `ask` for `127.0.0.1`, not `granted`; a name that only resolves to a class later can
  still be refused at request time.
- Installing: a manifest target with a class marker is listed in the install dialog with the same warning, and is
  stored for this device only.

## Stored grants from before this feature

No migration. A `Public` grant (a domain, `*`, or a URL with a name) never covers a request whose address is not
`Public`, so extensions that reached a program on this computer or a device in the network through one ask again.
A vault-wide _allow_ of an IP-literal or `localhost` target counts nowhere (R5) and is asked again on each device.
A _denied_ row of any scope still denies.

## Settings

The "Extensions" settings list a class grant with its class label and its device, and withdrawing it ends the
connections opened under it (FR-010).
