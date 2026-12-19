// Which parts of an extension permission are a wildcard that allows everything of its kind
// (contracts/permissions.md §Arten). Pure: `components/extensions/PermissionSummary.vue` shows it,
// `scripts/check-extensions-permission-scope.ts` tests it.

/**
 * The key under `extensions.permissions.everything` that names what a target `*` allows, or
 * `null` when the target is not such a wildcard. `notifications` only knows the target `*`, so it
 * allows nothing beyond the kind itself, and so does `peers`; `database` never accepts `*`.
 */
export function everythingKey(
  kind: string,
  action: string,
  target: string,
): string | null {
  if (
    target !== '*' ||
    kind === 'notifications' ||
    kind === 'peers' ||
    kind === 'database'
  ) {
    return null
  }
  return kind === 'remoteStorage' && action === 'add'
    ? 'remoteStorageAdd'
    : kind
}

/** Whether the action allows every action of its kind: only `web` has one (`*`, every method). */
export function isEveryAction(kind: string, action: string): boolean {
  return kind === 'web' && action === '*'
}

/** Whether the target says anything: the only target of `notifications` and `peers` is `*`. */
export function hasTarget(kind: string): boolean {
  return kind !== 'notifications' && kind !== 'peers'
}

/**
 * Whether a permission needs a warning: it allows everything of its kind (a target `*` or the web
 * action `*`), or its web target is not the public internet but a program on this computer or a
 * device in the own network. `addressClass` is what the host sends (`loopback`, `localNetwork`);
 * the UI never classifies an address itself.
 */
export function warnsFor(
  kind: string,
  action: string,
  target: string,
  addressClass?: string | null,
): boolean {
  return (
    everythingKey(kind, action, target) !== null ||
    isEveryAction(kind, action) ||
    (kind === 'web' && !!addressClass)
  )
}

/** A web target as the person reads it: without the class marker (`loopback+`, `lan+`) and
 * without the any-port `:*`, which the dialogs spell out in words. Only the authority is
 * touched: a `:*` ending the path (`/status:*`) belongs to the path and stays. */
export function shownTarget(target: string): string {
  return target
    .replace(/^(?:loopback|lan)\+/, '')
    .replace(/^((?:[a-z][a-z0-9+.-]*:\/\/)?[^/]*):\*(?=\/|$)/i, '$1')
}

/** Whether a web target names a plain `http` address. A socket is matched as `http` or `https`,
 * so a `ws://` target arrives as `http://`: both are not encrypted. */
export function isUnencrypted(target: string): boolean {
  return /^(?:(?:loopback|lan)\+)?http:\/\//.test(target)
}
