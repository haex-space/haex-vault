# Contract: Tauri commands and events

Extends spec 024's `contracts/tauri-commands.md` (link) and spec 085. Types are exported to `src/types/bindings/` with
`ts-rs`, as the existing ones. Payloads are structured data, never localized text.

## New: `connection_paths`

```text
connection_paths(remoteId: string | null) -> ConnectionEntry[]
```

```ts
type ConnectionEntry = {
  remoteId: string // hex endpoint id of the other device, the key the interface looks it up by
  purpose: 'link' | 'sync' | 'files' | 'extensions' // from the ALPN
  path: ConnectionPath
}
```

`remoteId = null` returns every open connection. One entry per open connection, so a device with sync and file access
open has two. The registry (research R1) is the only source, for every iroh connection of the app. The event
`connections-changed` (payload: the `remoteId`s whose entries changed) fires when an entry appears, disappears, or its
path class or relay host changes; the interface re-reads `connection_paths` for those. The new device's link endpoint
has no vault session, so the same command answers from the registry of that endpoint while a join runs.

## New type: `ConnectionPath`

```ts
type ConnectionPath =
  | { kind: 'none' }
  | { kind: 'local' }
  | { kind: 'internet' }
  | { kind: 'relay'; host: string } // host name of the iroh-Relay, nothing else
```

## Changed: `LinkingStatus` (main device, `sync_status` and the status event)

```ts
type LinkingStatus = {
  stage: 'code_shown' | 'awaiting_confirmation' | 'transferring' | 'paused' // + 'paused'
  newDeviceName?: string
  progress?: LinkProgress // transferring and paused
  remoteId?: string // the new device's endpoint, once connected: the key for `connection_paths`
}
```

Older callers that ignore the new field and the new stage keep working; the interface treats an unknown stage as
`transferring` without a path.

A main device can have **several** paused links (one per new device) besides the live one, so they are read through
`link_paused_list` below; `LinkingStatus` stays the one link in progress, as today.

## Changed: `LinkJoinState` (new device, `link_join_status` and the event)

```ts
type LinkJoinState =
  | { state: 'searching' }
  | { state: 'waiting_for_confirmation'; remoteId: string } // remoteId added
  | { state: 'transferring'; progress: LinkProgress; remoteId: string } // remoteId added
  | { state: 'paused'; progress: LinkProgress; reconnecting: boolean } // new
  | { state: 'done'; vaultName: string }
  | { state: 'failed'; reason: LinkFailure }
```

`LinkFailure` gains `cannot_continue` (FR-013: refused three times, retention time over, storage full, version
mismatch on continue). `connection_lost` is no longer the result of a break during the transfer; it stays for
a break before the transfer.

## New: `link_join_resume_now`

```text
link_join_resume_now() -> ()
```

Wakes the retry loop of a paused join so it dials at once (the page calls it when the app is in the foreground again).
Does nothing in any state but `paused`; never an error.

## New: `link_paused_list` (main device)

```text
link_paused_list() -> PausedLink[]
```

```ts
type PausedLink = {
  linkId: string // hex, as the interface needs a key for the list; never the session secret
  newDeviceName: string
  progress: LinkProgress | null // null when the host never announced a total
  startedAtMs: number
  endsAtMs: number // retention end
}
```

## New: `link_paused_cancel` (main device)

```text
link_paused_cancel(linkId: string) -> ()
```

Deletes the main device's record. A returning new device is then refused (contracts/wire.md) and learns that it cannot
continue.

## Changed: `link_join_start` (new device)

No change in input. The returned state and the events carry the new fields. A restart's continue is a separate
command because it needs the passphrase:

## New: `link_join_resume_after_restart` (stage E)

```text
link_join_resume_after_restart(args: { vaultName: string, passphrase: string }) -> LinkJoinState
```

Opens the paused vault `vaultName` with `passphrase`, reads `link_join_resume_no_sync` and continues like a pause in the
running app. A wrong passphrase is the usual wrong-passphrase error under the field. Also `link_paused_vaults() ->
string[]` lists the vault names with a `.paused` marker for the start page.

## New: `local_network_permission` and `local_network_request` (stage C2)

> Replaced by `system_permissions_list`, `system_permission_request` and `system_permissions_open_settings` of
> [spec 127](../../127-first-start-onboarding/contracts/tauri-commands.md).

```text
local_network_permission() -> LocalNetwork
local_network_request() -> LocalNetwork
local_network_open_settings()
```

```ts
type LocalNetwork = 'granted' | 'undecided' | 'denied' | 'not_required'
```

The first reads the system's answer and never asks; the second shows the system dialog when the permission is neither
granted nor refused for good, and answers with the outcome (FR-021). `not_required` is what the system says when it knows
no such permission (FR-024); the app has no version table. Neither command stores anything. A failing call is an error
the caller shows as a toast. On platforms without the permission both answer `not_required`. `undecided` is
"not allowed yet, and the system would still ask"; `denied` is refused for good. The third opens the app's page of the
system settings. Rust never asks by itself: only the interface does, after its sheet, so "Not now" is not followed by
the system dialog (T095).

## Events

No new event names: the existing status events carry the new fields. They stay throttled: a progress event only when the
whole percent or at least 1 MB changed (research R3); path changes are not part of the link status at all: they come through `connections-changed`.

## Cancel of a paused join

`link_join_cancel` (existing) is also the cancel of a paused join: it removes the partly filled vault and its marker.
No new command.
