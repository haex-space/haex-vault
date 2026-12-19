// The data that stays on this device (spec 112, R9): what the page of the settings does with the list
// the backend returns. Pure. The backend returns ids and numbers, never prose; the texts are the keys
// `settings.localData.kinds.<id>.name|purpose|loss|reason`, and for the two kinds of one extension the
// shared keys `settings.localData.extensionCache*` (what it declares safe to delete) and
// `settings.localData.extension*` (the rest, at own risk) with the extension's name filled in.
import type { LocalDataKind } from '../types/bindings/LocalDataKind.ts'
import type { LocalDataReport } from '../types/bindings/LocalDataReport.ts'
import { formatFileSize } from './passwords/format.ts'

const EXTENSION_DATA_PREFIX = 'extension-data:'
const EXTENSION_CACHE_PREFIX = 'extension-cache:'
const TEXTS = 'settings.localData'

/** The kinds of one scope: clearable, at own risk (spec 112 FR-015) and protected, apart. */
export type KindGroup = {
  clearable: LocalDataKind[]
  atOwnRisk: LocalDataKind[]
  protected: LocalDataKind[]
}

/** The page's sections: this vault on this device above what every vault of the device shares. */
export type GroupedKinds = {
  vault: KindGroup
  shared: KindGroup
}

/** `risk` is the line an at-own-risk kind shows instead of a reason. */
export type KindTextPart = 'name' | 'purpose' | 'loss' | 'reason' | 'risk'

/** Either kind of an extension: what it declares safe to delete, or the rest. */
export function isExtensionKind(kind: Pick<LocalDataKind, 'id'>): boolean {
  return (
    kind.id.startsWith(EXTENSION_DATA_PREFIX) ||
    kind.id.startsWith(EXTENSION_CACHE_PREFIX)
  )
}

/** A part of the test id of a kind: an extension's kinds by their kind, not by the extension. */
export function testIdOf(kind: Pick<LocalDataKind, 'id'>): string {
  if (kind.id.startsWith(EXTENSION_CACHE_PREFIX)) return 'extension-cache'
  if (kind.id.startsWith(EXTENSION_DATA_PREFIX)) return 'extension-data'
  return kind.id
}

/** The key of one text of a kind. The kinds of an extension have the same texts for every
 * extension. */
export function textKey(
  kind: Pick<LocalDataKind, 'id'>,
  part: KindTextPart,
): string {
  const capital = `${part[0]!.toUpperCase()}${part.slice(1)}`
  if (kind.id.startsWith(EXTENSION_CACHE_PREFIX)) {
    return `${TEXTS}.extensionCache${capital}`
  }
  if (kind.id.startsWith(EXTENSION_DATA_PREFIX)) {
    return `${TEXTS}.extension${capital}`
  }
  return `${TEXTS}.kinds.${kind.id}.${part}`
}

/** What the warning before an at-own-risk deletion says (spec 112 FR-015), in this order: the
 * author did not mark the data safe, it may hold keys or data that exist only on this device and
 * nothing brings back, the extension may lose data or stop working, and it is stopped first. Each
 * key takes the extension's name as `name`. */
export const RISK_WARNING_KEYS: readonly string[] = [
  `${TEXTS}.riskNotMarked`,
  `${TEXTS}.riskOnlyHere`,
  `${TEXTS}.riskBreaks`,
  `${TEXTS}.riskStops`,
]

/** Whether the delete button of the warning may be pressed: only after the person ticked that they
 * understand, and not while a deletion runs. */
export function riskConfirmable(acknowledged: boolean, busy: boolean): boolean {
  return acknowledged && !busy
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
    vault: { clearable: [], atOwnRisk: [], protected: [] },
    shared: { clearable: [], atOwnRisk: [], protected: [] },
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

/** Whether the page offers to delete the kind: a clearable or at-own-risk kind that holds data. An
 * empty kind and every protected kind offer nothing, whatever the size of the pages it keeps. */
export function offersDeletion(
  kind: Pick<LocalDataKind, 'canClear' | 'class'>,
): boolean {
  return (
    (kind.class === 'clearable' || kind.class === 'atOwnRisk') && kind.canClear
  )
}

/** Whether deleting the kind needs the warning the person acknowledges (spec 112 FR-015). */
export function needsAcknowledgement(
  kind: Pick<LocalDataKind, 'class'>,
): boolean {
  return kind.class === 'atOwnRisk'
}

/** What the page tells a person after a deletion (FR-012): the freed space, and why the file did not
 * shrink or what was left. `left` carries the backend's own words for what stayed and why. */
export type DeletionResult = {
  freedBytes: number
  /** More free disk space the compaction needed, when it was skipped for want of it. */
  needsBytes: number | null
  /** The deletion is whole: compacted and nothing left. */
  complete: boolean
  left: { what: string; why: string }[]
  /** A size after the deletion could not be read; `freedBytes` is a lower bound then. */
  measurementError: string | null
}

export function deletionResultOf(
  report: Pick<
    LocalDataReport,
    'freedBytes' | 'compacted' | 'needsBytes' | 'left' | 'measurementError'
  >,
): DeletionResult {
  return {
    freedBytes: report.freedBytes,
    needsBytes: report.needsBytes ?? null,
    complete: report.compacted && report.left.length === 0,
    left: report.left,
    measurementError: report.measurementError ?? null,
  }
}

/** Why a deletion did not start or did not run: a kind in use gives its reason, anything else is a
 * failure whose text the page shows next to a fixed sentence. */
export type DeletionFailure =
  { kind: 'busy'; reason: string } | { kind: 'refused' } | { kind: 'failed' }

export function deletionFailureOf(error: unknown): DeletionFailure {
  const code =
    typeof error === 'object' && error !== null
      ? (error as { kind?: unknown }).kind
      : undefined
  if (code === 'LocalDataBusy') {
    const reason = (error as { reason?: unknown }).reason
    return { kind: 'busy', reason: typeof reason === 'string' ? reason : '' }
  }
  if (
    code === 'LocalDataProtected' ||
    code === 'LocalDataNotFound' ||
    code === 'LocalDataNeedsAcknowledgement'
  ) {
    return { kind: 'refused' }
  }
  return { kind: 'failed' }
}

/** What "delete everything that may be deleted" deletes: the clearable kinds that hold data. Kinds
 * shared by every vault of this device only when the switch says so; protected and at-own-risk kinds
 * never. The backend makes the same choice (`kinds_to_clear`), so the confirmation lists what is
 * deleted. */
export function clearAllPlan(
  kinds: readonly LocalDataKind[],
  includeShared: boolean,
): LocalDataKind[] {
  return kinds.filter(
    (kind) =>
      kind.class === 'clearable' &&
      kind.canClear &&
      (includeShared || kind.scope === 'vault'),
  )
}

/** Whether the page offers the switch for shared kinds: some shared kind holds data that may be
 * deleted. */
export function offersSharedSwitch(kinds: readonly LocalDataKind[]): boolean {
  return clearAllPlan(kinds, true).some((kind) => kind.scope === 'shared')
}

/** What the one confirmation of "delete everything" says: every loss once, and the fixed sentence about
 * the other vaults only when a shared kind is part of it (FR-013). */
export function clearAllConfirmation(
  kinds: readonly LocalDataKind[],
  includeShared: boolean,
): {
  losses: { kind: LocalDataKind; lossKey: string }[]
  sharedWarningKey: string | null
} {
  const plan = clearAllPlan(kinds, includeShared)
  const seen = new Set<string>()
  const losses: { kind: LocalDataKind; lossKey: string }[] = []
  for (const kind of plan) {
    const key = lossKey(kind)
    if (seen.has(key)) continue
    seen.add(key)
    losses.push({ kind, lossKey: key })
  }
  return {
    losses,
    sharedWarningKey: plan.some((kind) => kind.scope === 'shared')
      ? `${TEXTS}.sharedWarning`
      : null,
  }
}

/** The result of deleting everything: one entry per kind, in the order the backend deleted them, and
 * what they freed together. A kind in use or only partly deleted has `complete: false`. */
export type ClearAllResult = {
  freedBytes: number
  kinds: (DeletionResult & { kindId: string })[]
}

export function clearAllResultOf(
  reports: readonly (Parameters<typeof deletionResultOf>[0] & {
    kindId: string
  })[],
): ClearAllResult {
  const kinds = reports.map((report) => ({
    kindId: report.kindId,
    ...deletionResultOf(report),
  }))
  return {
    freedBytes: kinds.reduce((sum, kind) => sum + kind.freedBytes, 0),
    kinds,
  }
}
