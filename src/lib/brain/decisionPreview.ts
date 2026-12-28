// What the question before one of the user's decisions about the knowledge base shows (haex-brain
// spec 001, FR-016, FR-017): words instead of the ids of the call. The claims and sources are read
// from the vault (`brain_disagreement_preview`, `brain_source_preview`); only the decision itself
// comes from the call. Pure.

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

interface Atom {
  kind: string
  value: unknown
}

interface StoredDecision {
  kind: 'trust' | 'hold_both' | 'own_position'
  claim?: string
  text?: string
}

interface ClaimJson {
  id: string
  page: { title: string }
  content: {
    free_text?: string
    structured?: {
      subject?: Atom
      property?: Atom | null
      value?: Atom
      scope?: Atom[]
    }
  } | null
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
  text: string | null
  quotes: { text: string | null; source: string }[]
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

function atomText(atom: Atom | null | undefined): string {
  if (!atom) return ''
  if (atom.value && typeof atom.value === 'object') {
    return Object.values(atom.value).join(' ')
  }
  return String(atom.value)
}

function claimText(content: ClaimJson['content']): string | null {
  if (content?.free_text) return content.free_text
  const claim = content?.structured
  if (!claim) return null
  const about = [atomText(claim.subject), atomText(claim.property)]
    .filter(Boolean)
    .join(', ')
  const scope = (claim.scope ?? []).map(atomText).join(', ')
  return `${about}: ${atomText(claim.value)}${scope ? ` (${scope})` : ''}`
}

const LETTERS = ['A', 'B'] as const

/** `undefined` when the call names a claim that is none of the two: nothing to approve. */
export function shownDisagreement(
  input: Record<string, unknown>,
  stored: DisagreementJson,
): ShownDisagreement | undefined {
  const letterOf = (claim: string | undefined) =>
    LETTERS[stored.claims.findIndex((c) => c.id === claim)]
  const kind = input.decision as ShownDecision['kind']
  const letter =
    kind === 'trust' ? letterOf(input.claimId as string) : undefined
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
  return {
    claims: stored.claims.map((claim, index) => ({
      letter: LETTERS[index] ?? 'B',
      page: claim.page.title,
      text: claimText(claim.content),
      quotes: claim.quotes.flatMap((quote) =>
        quote.source
          ? [{ text: quote.text ?? null, source: quote.source.locator }]
          : [],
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
