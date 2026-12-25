// What the connection info of a device shows (spec 106, user story 2): one block per open connection
// to it, in a fixed order, so the same device reads the same wherever it is shown. Pure, so a
// failing case names the input.
import type { Purpose } from '@bindings/Purpose'

/** How the connection reaches the other device. */
export type ConnectionKind = 'none' | 'local' | 'internet' | 'relay'

/**
 * What this reads of a `ConnectionEntry` (the generated binding fits it). Declared here, not
 * imported, so the scripts' own typecheck does not follow the binding's relative imports.
 */
export interface ConnectionEntryView {
  purpose: Purpose
  path: { kind: string; host?: string }
}

export interface ConnectionBlock {
  /** What the connection is for; `null` for the one block of a device with no connection. */
  purpose: Purpose | null
  kind: ConnectionKind
  /** The iroh-Relay's host name, only for `relay`. */
  host?: string
  /** The system keeps the app off the local network, so a direct path there cannot form. */
  localNetworkBlocked?: true
}

const PURPOSE_ORDER: Purpose[] = ['link', 'sync', 'files', 'extensions']

const KINDS: ReadonlySet<string> = new Set([
  'none',
  'local',
  'internet',
  'relay',
])

function isKind(kind: string): kind is ConnectionKind {
  return KINDS.has(kind)
}

/**
 * The blocks of `entries`: none yet is one `none` block, otherwise one block per entry ordered
 * link, sync, files, extensions. A path of a kind this build does not know is shown as `none`
 * rather than hidden. `localNetworkBlocked` marks the `relay` blocks only (FR-022): a direct
 * connection needs no explanation.
 */
export function connectionBlocks(
  entries: readonly ConnectionEntryView[],
  localNetworkBlocked = false,
): ConnectionBlock[] {
  if (entries.length === 0) return [{ purpose: null, kind: 'none' }]
  const rank = (purpose: Purpose) => {
    const index = PURPOSE_ORDER.indexOf(purpose)
    return index === -1 ? PURPOSE_ORDER.length : index
  }
  return [...entries]
    .sort((a, b) => rank(a.purpose) - rank(b.purpose))
    .map((entry) => {
      const kind = entry.path.kind
      if (!isKind(kind)) return { purpose: entry.purpose, kind: 'none' }
      if (kind === 'relay') {
        return {
          purpose: entry.purpose,
          kind,
          // iroh names its hosts with the root's dot at the end, which reads as a typing error.
          host: entry.path.host?.replace(/\.$/, ''),
          ...(localNetworkBlocked && { localNetworkBlocked }),
        }
      }
      return { purpose: entry.purpose, kind }
    })
}
