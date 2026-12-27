// The text key of a backend error on the start page. Pure, so `scripts/check-error-key.ts` runs it
// without vue.

/**
 * The `errors.*` key for an error a Tauri command rejected with. The backend names error kinds in
 * PascalCase (`NameConflict`); the texts are keyed in camelCase (`nameConflict`). A rejection
 * without a kind falls back to `openFailed`.
 */
export function errorKey(error: unknown): string {
  const kind = (error as { kind?: unknown } | null | undefined)?.kind
  if (typeof kind !== 'string' || kind.length === 0) return 'openFailed'
  return kind.charAt(0).toLowerCase() + kind.slice(1)
}

/** The kinds opening a vault fails with, and the text each has. */
const OPEN_ERROR_KEYS = new Map<string, string>([
  ['WrongPassphrase', 'wrongPassphrase'],
  ['NotFound', 'vaultNotFound'],
  ['VaultAlreadyOpenElsewhere', 'vaultAlreadyOpenElsewhere'],
  ['VaultAlreadyActive', 'vaultAlreadyActive'],
  ['CrdtIo', 'vaultIo'],
  ['PathResolution', 'vaultIo'],
  ['Io', 'vaultIo'],
  ['CrdtSqlite', 'vaultUnreadable'],
  ['NotAValidInstance', 'vaultUnreadable'],
  // The vault holds a migration this build does not know: it was last opened by a newer one.
  ['MigrationMissingFromSource', 'vaultNewerVersion'],
  ['CrdtInit', 'vaultIncompatible'],
  ['CrdtHlc', 'vaultIncompatible'],
  ['DeviceIdMismatch', 'vaultIncompatible'],
  ['MigrationContentDrift', 'vaultIncompatible'],
  ['MigrationCompatibility', 'vaultIncompatible'],
  ['CrdtAlreadyInstalled', 'vaultIncompatible'],
])

/** The `errors.*` key for an error of opening a vault, `undefined` for a kind without its own. */
export function openErrorKey(error: unknown): string | undefined {
  const kind = (error as { kind?: unknown } | null | undefined)?.kind
  return typeof kind === 'string' ? OPEN_ERROR_KEYS.get(kind) : undefined
}
