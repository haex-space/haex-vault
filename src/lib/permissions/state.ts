// What the states of the system's permissions mean for the window (spec 127, data-model.md).
import type { SystemPermission } from '@bindings/SystemPermission'
import type { SystemPermissionState } from '@bindings/SystemPermissionState'

/** `SystemPermissionEntry` of the bindings, restated because the scripts' Node resolution cannot
 * load bindings that import other bindings. */
interface Entry {
  permission: SystemPermission
  state: SystemPermissionState
}

/** The state of one permission; `null` where this system has no such permission. */
export function permissionState(
  entries: readonly Entry[],
  permission: SystemPermission,
): SystemPermissionState | null {
  return entries.find((entry) => entry.permission === permission)?.state ?? null
}

/**
 * Whether what needs the permission cannot work for sure. One the system does not have stops
 * nothing, and of one that cannot be read nothing is claimed.
 */
export function permissionMissing(
  state: SystemPermissionState | null,
): boolean {
  return state === 'undecided' || state === 'refused' || state === 'denied'
}
