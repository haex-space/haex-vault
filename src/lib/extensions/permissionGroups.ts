// The declared permissions of an extension grouped by kind for the install dialog (spec 017
// FR-067). Pure: `components/extensions/InstallDialog.vue` shows the groups,
// `scripts/check-extensions-permission-groups.ts` tests it.
import { everythingKey, isEveryAction, warnsFor } from './permissionScope.ts'

/** The part of a permission the grouping reads. */
export interface GroupablePermission {
  kind: string
  action: string
  target: string
  /** For `web`: `loopback` or `localNetwork` when the target is not public. */
  addressClass?: string | null
}

export interface PermissionGroup<T extends GroupablePermission> {
  kind: string
  rows: T[]
  /** Some row needs a warning: it allows everything of its kind (a target `*` or the web action
   * `*`) or reaches a program on this computer or a device in the network. */
  warn: boolean
}

/** Whether the permission is a wildcard that allows everything of its kind. */
export function hasWildcard(row: GroupablePermission): boolean {
  return (
    everythingKey(row.kind, row.action, row.target) !== null ||
    isEveryAction(row.kind, row.action)
  )
}

/** The permissions by kind, the groups in the order their kind first appears. */
export function groupPermissions<T extends GroupablePermission>(
  rows: readonly T[],
): PermissionGroup<T>[] {
  const groups = new Map<string, PermissionGroup<T>>()
  for (const row of rows) {
    let group = groups.get(row.kind)
    if (!group) {
      group = { kind: row.kind, rows: [], warn: false }
      groups.set(row.kind, group)
    }
    group.rows.push(row)
    group.warn ||= warnsFor(row.kind, row.action, row.target, row.addressClass)
  }
  return [...groups.values()]
}
