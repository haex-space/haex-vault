// The data that stays on this device (spec 112, R9): what the page of the settings does with the list
// the backend returns. Pure. The backend returns ids and numbers, never prose; the texts are the keys
// `settings.localData.kinds.<id>.name|purpose|loss|reason`, and for the kind of one extension the
// shared keys `settings.localData.extension*` with the extension's name filled in.
import type { LocalDataKind } from '../types/bindings/LocalDataKind.ts'
import { formatFileSize } from './passwords/format.ts'

const EXTENSION_PREFIX = 'extension-data:'
const TEXTS = 'settings.localData'

/** The kinds of one scope, clearable ones apart from the protected ones. */
export type KindGroup = {
  clearable: LocalDataKind[]
  protected: LocalDataKind[]
}

/** The page's sections: this vault on this device above what every vault of the device shares. */
export type GroupedKinds = {
  vault: KindGroup
  shared: KindGroup
}

export type KindTextPart = 'name' | 'purpose' | 'loss' | 'reason'

export function isExtensionKind(kind: Pick<LocalDataKind, 'id'>): boolean {
  return kind.id.startsWith(EXTENSION_PREFIX)
}

/** The key of one text of a kind. The kind of an extension has the same texts for every extension. */
export function textKey(
  kind: Pick<LocalDataKind, 'id'>,
  part: KindTextPart,
): string {
  if (isExtensionKind(kind)) {
    return `${TEXTS}.extension${part[0]!.toUpperCase()}${part.slice(1)}`
  }
  return `${TEXTS}.kinds.${kind.id}.${part}`
}

/** The key of the sentence that says what is lost when a clearable kind is deleted. */
export function lossKey(kind: Pick<LocalDataKind, 'id'>): string {
  return textKey(kind, 'loss')
}

/** The key of the one-line reason a protected kind shows. */
export function reasonKey(kind: Pick<LocalDataKind, 'id'>): string {
  return textKey(kind, 'reason')
}

/** What a confirmation says: the loss of the kind and, for a kind shared by every vault of this
 * device, the fixed sentence that the other vaults lose it too (FR-013). */
export function confirmationOf(kind: Pick<LocalDataKind, 'id' | 'scope'>): {
  lossKey: string
  sharedWarningKey: string | null
} {
  return {
    lossKey: lossKey(kind),
    sharedWarningKey: kind.scope === 'shared' ? `${TEXTS}.sharedWarning` : null,
  }
}

/** Sections in the order of the page; inside one the backend's order is kept. */
export function groupKinds(kinds: readonly LocalDataKind[]): GroupedKinds {
  const grouped: GroupedKinds = {
    vault: { clearable: [], protected: [] },
    shared: { clearable: [], protected: [] },
  }
  for (const kind of kinds) {
    grouped[kind.scope][kind.class].push(kind)
  }
  return grouped
}

/** The sum of the sizes of the kinds, which is the total the backend reports. */
export function totalBytes(kinds: readonly LocalDataKind[]): number {
  return kinds.reduce((sum, kind) => sum + kind.bytes, 0)
}

/** `1.50 KiB`; the same format as everywhere else in the app. */
export function formatKindSize(bytes: number): string {
  return formatFileSize(bytes)
}

/** Whether the page offers to delete the kind: only a clearable kind that holds data. An empty kind
 * and every protected kind offer nothing, whatever the size of the pages it keeps. */
export function offersDeletion(
  kind: Pick<LocalDataKind, 'canClear' | 'class'>,
): boolean {
  return kind.class === 'clearable' && kind.canClear
}
