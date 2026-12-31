// What the question before one of the user's decisions about the knowledge base shows (haex-brain
// spec 001, FR-016, FR-017): words instead of the ids of the call. The claims and sources are read
// from the vault (`brain_disagreement_preview`, `brain_source_preview`); only the decision itself
// comes from the call. Pure.

import {
  shownStatement,
  type ClaimContent,
  type ShownStatement,
} from './statement.ts'

export const BRAIN_DECISION_TOOLS = [
  'brain_add_page',
  'brain_decide',
  'brain_rate_source',
  'brain_keep_full_copy',
] as const

export type BrainDecisionTool = (typeof BRAIN_DECISION_TOOLS)[number]

export function isBrainDecision(
  toolName: string,
): toolName is BrainDecisionTool {
  return (BRAIN_DECISION_TOOLS as readonly string[]).includes(toolName)
}

interface StoredDecision {
  kind: 'trust' | 'hold_both' | 'own_position'
  claim?: string
  text?: string
}

interface ClaimJson {
  id: string
  page: { title: string }
  content: ClaimContent | null
  /** A removed quote comes as `{ removed }`, without text and source. */
  quotes: { text?: string | null; source?: { locator: string } }[]
}

interface Settlement {
  status: 'open' | 'decided' | 'dismissed_as_false_alarm'
  decision: StoredDecision | null
  decision_reason: string | null
  settled_at: string | null
}

/** A disagreement as `brain_disagreements` shows it. */
export interface DisagreementJson extends Settlement {
  reason: string
  explanation: string | null
  claims: ClaimJson[]
}

export interface ShownClaim {
  letter: 'A' | 'B'
  page: string
  /** `null` when the content was removed. */
  statement: ShownStatement | null
  /** `null` for a quote that was removed or is withheld. */
  quotes: ({ text: string; source: string } | null)[]
  /** The one the new decision trusts. */
  trusted: boolean
}

export interface ShownDecision {
  kind: StoredDecision['kind'] | 'false_alarm'
  /** The trusted claim. */
  letter?: 'A' | 'B'
  /** The user's own position. */
  position?: string
  reason?: string
  at?: string
}

export interface ShownDisagreement {
  claims: ShownClaim[]
  reason: string
  explanation: string | null
  next: ShownDecision
  /** The decision the new one replaces. */
  previous: ShownDecision | null
}

const LETTERS = ['A', 'B'] as const

/**
 * `undefined` when there is nothing that can be approved: the call names a claim that is none of
 * the two or one whose content is gone, or a claim says more than can be shown here.
 */
export function shownDisagreement(
  input: Record<string, unknown>,
  stored: DisagreementJson,
  decimal = '.',
): ShownDisagreement | undefined {
  // The call may spell an id in any way the vault reads it: capitals, no hyphens, a URN.
  const plain = (id: unknown) =>
    String(id)
      .toLowerCase()
      .replace(/^urn:uuid:|[{}-]/g, '')
  const letterOf = (claim: unknown) =>
    LETTERS[stored.claims.findIndex((c) => plain(c.id) === plain(claim))]
  const kind = input.decision as ShownDecision['kind']
  const letter = kind === 'trust' ? letterOf(input.claimId) : undefined
  if (kind === 'trust' && !letter) return undefined

  let previous: ShownDecision | null = null
  if (stored.status !== 'open') {
    previous = {
      kind: stored.decision?.kind ?? 'false_alarm',
      letter: letterOf(stored.decision?.claim),
      position: stored.decision?.text,
      reason: stored.decision_reason ?? undefined,
      at: stored.settled_at ?? undefined,
    }
  }
  const statements = stored.claims.map((claim) =>
    shownStatement(claim.content, decimal),
  )
  if (statements.includes(undefined)) return undefined
  if (letter && !statements[LETTERS.indexOf(letter)]) return undefined
  return {
    claims: stored.claims.map((claim, index) => ({
      letter: LETTERS[index] ?? 'B',
      page: claim.page.title,
      statement: statements[index] ?? null,
      quotes: claim.quotes.map(({ text, source }) =>
        text && source ? { text, source: source.locator } : null,
      ),
      trusted: letter === LETTERS[index],
    })),
    reason: stored.reason,
    explanation: stored.explanation,
    next: {
      kind,
      letter,
      position: input.position as string | undefined,
      reason: input.reason as string | undefined,
    },
    previous,
  }
}
