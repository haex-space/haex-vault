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
