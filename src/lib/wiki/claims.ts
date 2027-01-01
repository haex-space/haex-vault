// The claims of a wiki page as the app shows them: which card stands where, its number, and what is
// wrong with it. Pure.
import type { WikiClaim, WikiHead, WikiReference } from './types.ts'

/** What a reader has to know before relying on a claim; the worst one counts. */
export type ClaimState =
  | 'missing'
  | 'removed'
  | 'retired'
  | 'proposed'
  | 'resting'
  | 'disputed'
  | 'expired'
  | 'recheck'
  | 'ok'

export function claimState(claim: WikiClaim | null): ClaimState {
  if (!claim) return 'missing'
  if (!claim.content) return 'removed'
  if (claim.status === 'retired') return 'retired'
  // A text may reference one that has not passed intake; the page does not list it.
  if (claim.status === 'proposed') return 'proposed'
  if (claim.resting) return 'resting'
  if (claim.disagreements.length > 0) return 'disputed'
  if (claim.freshness.state === 'expired') return 'expired'
  return claim.recheck ? 'recheck' : 'ok'
}

export interface ClaimEntry {
  id: string
  /** The number its marks in the text carry; `null` for a claim the text does not reference. */
  number: number | null
  claim: WikiClaim | null
}

/** Every referenced claim with its number, in the order of the text; an embed has none. */
function numbered(references: readonly WikiReference[]): Map<string, number> {
  const numbers = new Map<string, number>()
  for (const { claim_id: id, embed } of references) {
    if (!embed && !numbers.has(id)) numbers.set(id, numbers.size + 1)
  }
  return numbers
}

/** Every claim of a page and its text by id: referenced ones first, by number, then the rest. */
export function claimEntries(
  heads: readonly WikiHead[],
  claims: readonly WikiClaim[],
): Map<string, ClaimEntry> {
  const references = heads.flatMap((head) => head.references)
  const entries = new Map<string, ClaimEntry>()
  const known = new Map(claims.map((claim) => [claim.id, claim]))
  for (const { claim_id: id, claim } of references) {
    if (claim) known.set(id, claim)
  }
  for (const [id, number] of numbered(references)) {
    entries.set(id, { id, number, claim: known.get(id) ?? null })
  }
  for (const id of [...references.map((r) => r.claim_id), ...known.keys()]) {
    if (entries.has(id)) continue
    entries.set(id, { id, number: null, claim: known.get(id) ?? null })
  }
  return entries
}

/** What a statement of the user can be. */
export const STATEMENT_TYPES = [
  'assessment',
  'definition',
  'event',
  'formula',
  'measured_value',
  'opinion',
  'procedure',
  'software_behaviour',
] as const

/** A date as far as it is known, as haex-brain takes it. */
export interface PartialDate {
  year: number
  month: number | null
  day: number | null
}

/** The date in `2026`, `2026-12` or `2026-12-30`; `null` for anything else. */
export function parsePartialDate(text: string): PartialDate | null {
  const parts =
    /^(\d{4})(?:-(0[1-9]|1[0-2])(?:-(0[1-9]|[12]\d|3[01]))?)?$/.exec(text)
  if (!parts) return null
  const [, year, month, day] = parts
  // Four hundred years on, the calendar is the same; `Date.UTC` reads years below 100 as 19xx.
  const days = new Date(Date.UTC(Number(year) + 400, Number(month), 0))
  if (day && Number(day) > days.getUTCDate()) return null
  return {
    year: Number(year),
    month: month ? Number(month) : null,
    day: day ? Number(day) : null,
  }
}
