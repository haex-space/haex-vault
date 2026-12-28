# Contract: Tauri commands

## System permissions

Replace `local_network_permission`, `local_network_request` and `local_network_open_settings` of spec 106.

```ts
type SystemPermission =
  | 'localNetwork'
  | 'notifications'
  | 'camera'
  | 'allFiles'
  | 'microphone'
  | 'contacts'
type SystemPermissionState =
  'granted' | 'undecided' | 'refused' | 'denied' | 'unknown'
```

### `system_permissions_list`

```ts
() → { permission: SystemPermission; state: SystemPermissionState }[]
```

Only the permissions this system has; an empty list on a desktop. Never asks. A permission whose state cannot be read is
listed as `unknown` and the reason is logged, so one failure neither hides the others nor looks like a permission this
system does not have.

### `system_permission_request`

```ts
{ permission: SystemPermission } → SystemPermissionState | null
```

Asks for `undecided` and `refused` and answers once the person did; for `granted` and `denied` it answers without asking.
`null` where the system has no such permission. For `allFiles` from Android 11 on it opens the system's page and answers with
the state at that moment. A second call waits for an open question of the system; a page of the settings is only opened
and not waited for, so a second call for it opens it again.

### `system_permissions_open_settings`

```ts
() → nothing
```

Opens HaexVault's page in the system's settings. Fails with `Io` where there is none.

None of the three needs an open vault. They are not in the catalog of actions: the answer to a system permission is the
person's own.

## Onboarding

### `onboarding_due`

```ts
() → boolean
```

As in the table of [data-model.md](../data-model.md). A mark that cannot be written is logged and does not change the answer.

### `onboarding_leave`

```ts
() → nothing
```

Writes the mark. A repeated call is no failure.

## Names and leaving

### `device_suggested_name`

```ts
() → string | null
```

The name the system knows for this device, without an open vault.

### `link_join_start` (spec 024)

An empty or blank `deviceName` is refused with `InvalidInput` before a vault is created.

### `link_join_open`

```ts
() → InstanceInfo
```

Opens the vault of the link that just finished, with the passphrase it was started or continued with, and does everything
`open_instance` does. The passphrase is taken out for this one call, so a second call, or one without a finished link, fails
with `InvalidInput`; so does a call after another vault was opened. Otherwise it fails as `open_instance` does. The
passphrase is never part of an answer or an event.

### `platform_leave_app`

```ts
() → nothing
```

Puts the app in the background on Android; does nothing elsewhere.

## Plugin `haex-android`

- `permissionKnown { permission } → { known: boolean }` replaces `localNetworkRequired`.
- `leaveApp` calls `moveTaskToBack(true)`.
- New aliases `notifications` (`POST_NOTIFICATIONS`) and `camera` (`CAMERA`).
