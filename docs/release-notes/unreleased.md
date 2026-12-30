# Release notes: not released yet

Lines for the notes of the next release. The release workflow writes only a fixed header and the
list of merged pull requests (`.github/workflows/release.yml`), so whoever cuts the release pastes
these lines into the notes and deletes the entry here.

## Extensions: WebSockets, and programs on this computer or in your network (spec 123)

- Extensions can open WebSocket connections through HaexVault (`ws://`, `wss://`), with the same
  `web` permission as HTTP, now with the action `connect`. A program on this computer (for example
  a local server the person installed) and a device in your network have a permission of their own,
  with a warning in the install dialog and in the question, and it holds on one device only.
- The action `*` of a `web` permission still means every HTTP method and does not include
  `connect`: an extension that needs a WebSocket declares `connect`.
- **Extensions ask again** if they reached a program on this computer or a device in your network
  through a `*` or a domain permission, for example a NAS or a router by name. Those permissions
  never covered such addresses on purpose; before this update the check did not look at the
  address a name resolved to.
- A permission that names an IP address or `localhost` (`http://127.0.0.1:9000/*`,
  `http://192.168.1.5/*`) and was given for the whole vault now holds for one device. It is asked
  again on every device.
- HaexVault never connects an extension to its own ports (the sync server, the MCP server and
  other listeners of this app), whatever the permissions say.

### Going back to an older version

An older HaexVault does not know the address class and ignores such a permission row. A remembered
denial for a class is then not applied on that device, and the extension is checked by name only,
as before this update.

## Several accounts per provider (spec 128)

- A vault can hold several accounts of Claude Code, Codex and Abacus AI. "Add provider" offers a
  vendor also when it has an account already. Each account has its own name, models, favorites and
  sign-in; a second account is shown with a number until you give it a name.
- HaexVault never switches to another account by itself: on a usage limit the chat shows the error,
  and you pick a model of another account.
- Signing out and removing are about one account. The program is removed separately, for all accounts.

### Devices with an older version

Update every linked device before you add a second account. An older HaexVault shows one of the
accounts only, and signing in, signing out or removing there acts on several: with Abacus AI, signing
in there deletes the other accounts.
