# Contract: user interface

## `LinkTransfer.vue` (shared by `LinkSheet.vue` and `LinkDeviceView.vue`)

Props: `progress: LinkProgress | null`, `remoteId: string | null` (for the connection info), `paused: boolean`, `reconnecting: boolean`,
`label: string` (what is happening, localized by the caller). Emits `cancel` from the paused state (continuing is automatic, so there is no `continue`).

Layout, top to bottom, centered as the two views do today:

1. The squirrel (`SquirrelNut`, 80 px) while `progress` moves and not paused; absent when paused, done, failed.
2. The label.
3. `UiProgress` (indeterminate while `progress` is `null`).
4. One line: `47 %` · `212 of 480 MB` · `8.3 MB/s`. Each part is absent while unknown: no size before the total, no speed
   before one is measured or after data stopped. Never `0 of 0 MB`, `NaN`, `Infinity`.
5. `ConnectionInfo` (below) at the end of that line, given `remoteId`.
6. Paused only: the standing state "Paused: <name>, <percent>", with a hint (`reconnecting` ? "Connecting again …" :
   "Waiting for the other device") and the one button "Cancel". No error text inline; a refusal ending the pause is a
   toast (`toast.error` with a fixed id `link-cannot-continue`).

Reduced motion: as `Loader.vue` has it (the first frame, slowly fading); the squirrel is not animated.

## `ConnectionInfo.vue` (one component, used everywhere)

Lives in `src/components/connection/`. Props: `remoteId: string | null` (the other device's endpoint id; `null` or
unknown shows "no connection"). It renders the info button (icon `lucide:info`, `aria-label` from `connection.info.open`)
and its popover. It reads `connection_paths(remoteId)` and re-reads on `connections-changed` for that id, so it follows
a path while open. It has no knowledge of linking, sync or files: the places that show another device pass its
`remoteId`. Places: the link views (through `LinkTransfer`), the list of own devices, the file manager's places that
are another device or a contact, the extension peers; the first task of stage B2 lists every UI place that shows such
a device, and a place not on the list is a bug, not an exception.

With several entries for one device (synchronization, file access, extension channel) the popover shows one block per
entry, labeled by its purpose (`connection.info.purpose.*`); with none it shows the `none` block. Content of a block by
`path.kind`:

| kind       | Title                     | Line                                                                                                                                     |
| ---------- | ------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `none`     | No connection yet         | The devices have not found each other yet.                                                                                               |
| `local`    | Direct, local network     | The two devices talk to each other directly in your local network.                                                                       |
| `internet` | Direct, over the internet | The two devices talk to each other directly over the internet.                                                                           |
| `relay`    | Through an iroh-Relay     | The data goes through the iroh-Relay `<host>`. That is slower than a direct connection; it changes by itself when a direct one is found. |

It follows the prop while open. It shows no address, no key, no other device's identifier. A link with the host name is
not offered.

## `LocalNetworkSheet.vue` and the blocked state (stage C2)

Lives in `src/components/permissions/`. Shown by the link views (both devices) and by the start of the own-device
synchronization, once per start of such a thing, when `local_network_permission()` is `undecided`; never when it is `granted`, `denied` (refused for good, FR-021)
or `not_required`. It is mounted once in `app.vue` and opened by `useLocalNetwork().ensureAskedAsync()`. It says in the app's own
words what the permission is for (finding and reaching your other devices on the same network) and that everything also
works without it, only slower, through an iroh-Relay. It also prepares for Android's own words, which ask about nearby
devices and their position, and says that HaexVault does not determine the position. Two buttons: "Allow" (calls `local_network_request`) and "Not now"
(continues through the relay). After the answer the sheet closes; no success line (FR-018).

`ConnectionInfo.vue` gets one more line in the `relay` block, only when `local_network_permission()` is `denied` or
`undecided`: "The
local network is blocked: HaexVault is not allowed to use it." and a button "Open settings", which opens the app's page of
the system settings. It is a standing state, inline, not a toast. The state is read at every opening and again
when the app comes back to the front with the info open.

## Texts

Keys, German and English, under `connection.info.*` (shared by every place) and `link.paused.*`:
`connection.info.open`, `connection.info.purpose.link`, `.sync`, `.files`, `.extensions`, `connection.info.none.title`, `connection.info.none.text`, `connection.info.local.title`, `connection.info.local.text`,
`connection.info.internet.title`, `connection.info.internet.text`, `connection.info.relay.title`, `connection.info.relay.text`,
`link.size` (`{done} of {total} MB`), `link.paused.title`, `link.paused.waiting`, `link.paused.reconnecting`,
`link.paused.cancel`, `link.cannotContinue`. The user-facing name is HaexVault; the text says "iroh-Relay", never a bare
"Relay". The existing `onboarding.link.percent` and `settings.link.percent` stay where they are used by e2e tests or
move into the component with their test ids unchanged.

Keys of stage C2: `permissions.localNetwork.title`, `.text`, `.allow`, `.later`, and
`connection.info.localNetworkBlocked.text`, `connection.info.localNetworkBlocked.open`; German and English, the
user-facing name is HaexVault, "iroh-Relay" never a bare "Relay".

## Test ids

Kept: `link-progress`, `link-transfer-bar`, `link-progress-bar`, `link-progress-percent`. New: `link-transfer-size`,
`link-transfer-speed`, `link-transfer-squirrel`, `connection-info-button`, `connection-info`, `connection-info-kind` (the
`path.kind` as an attribute, one per entry), `link-paused`, `link-paused-cancel`; stage C2: `local-network-sheet`,
`local-network-allow`, `local-network-later`, `connection-info-blocked`, `connection-info-open-settings`.

## Start page, after a restart (stage E)

A paused vault is listed on the start page as an entry "Linking paused: <vault name>" with the button "Continue", which
asks for the vault's passphrase under its field and calls `link_join_resume_after_restart`, and "Remove".

## Places (stage B2, T038)

Every place of the interface that shows another device, or a contact's device, reachable over iroh, with the field that
gives its endpoint id. A place that is missing here is a bug, not an exception (FR-005).

| Place                                           | Component                                                | Endpoint id from                | Shown                                 |
| ----------------------------------------------- | -------------------------------------------------------- | ------------------------------- | ------------------------------------- |
| Link, main device                               | `link/LinkTransfer.vue` in `settings/LinkDeviceView.vue` | `LinkingStatus.remoteId`        | from the new device's connection on   |
| Link, new device                                | `link/LinkTransfer.vue` in `onboarding/LinkSheet.vue`    | `LinkJoinState.remoteId`        | from the main device's connection on  |
| Devices of the vault (settings, "Föderation")   | `settings/DeviceRow.vue`                                 | `VaultDevice.endpointId`        | every other device, online or not     |
| File manager, "Geräte" in the sidebar           | `files/Sidebar.vue` (devices section)                    | `FilesPeerDevice.endpointId`    | while the device is reachable         |
| File manager, a contact's shares in the sidebar | `files/Sidebar.vue` (contacts section, one per share)    | `FilesReceivedShare.endpointId` | while the share's device is reachable |

Not places, with the reason:

- `contacts/FileSharesSection.vue`, `files/SharesList.vue`: the shares this vault _gave_ to contacts and their levels.
  Nothing is dialed from here; a contact's device connects to this one, and no row shows that connection.
- `files/Places.vue` ("Favoriten"): pinned folders of other sources. It names a source but opens no connection of
  its own; the source's row in the sidebar above carries the info.
- Extension peers (`extensions/PeerInvitationDialog.vue`): the prompt comes before any connection exists, and once
  an invitation is accepted the lobby and its peers are drawn by the extension inside its own frame, not by the host's
  interface. There is no host list of connected extension peers to put the info on. The registry lists these
  connections (`purpose = extensions`), so they show in the info of the contact's device wherever that is shown.
- `chat/PeerConversation.vue`: a conversation runs over Nostr gift wraps, not iroh (spec 072); it has no connection.
