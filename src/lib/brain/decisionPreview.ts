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
    position?: Holder | null
    structured?: Record<string, unknown>
  } | null
  /** A removed quote comes as `{ removed }`, without text and source. */
  quotes: { text?: string | null; source?: { locator: string } }[]
}

interface Holder {
  holder: string
  given_on?: PartialDate | null
}

interface PartialDate {
  year: number
  month?: number | null
  day?: number | null
}

export type Hedge =
  'epistemic' | 'reported' | 'approximation' | 'generality' | 'bound'

/** Everything a claim says: nothing that changes its meaning may be left out. */
export interface ShownStatement {
  text: string
  negated: boolean
  /** For an order: `text` happened before or after `other`. */
  order?: { relation: 'before' | 'after'; other: string }
  hedges: Hedge[]
  scope: string
  qualifiers: string
  holder?: { name: string; on?: string }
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

// Below, `undefined` means: this renderer cannot say all of it, so nothing is approved.

type Tagged = { kind?: unknown; value?: unknown }

// Set by each call of `shownDisagreement`, which is synchronous.
let decimalMark = '.'
const numberText = (value: number) => String(value).replace('.', decimalMark)

function measureText(measure: unknown): string | undefined {
  const { value, unit, uncertainty, ...rest } = (measure ?? {}) as Record<
    string,
    unknown
  >
  if (typeof value !== 'number' || Object.keys(rest).length) return undefined
  const error =
    typeof uncertainty === 'number' ? ` ± ${numberText(uncertainty)}` : ''
  return `${numberText(value)}${error}${unit ? ` ${String(unit)}` : ''}`
}

function atomText(atom: unknown): string | undefined {
  const { kind, value } = (atom ?? {}) as Tagged
  if (kind === 'measure') return measureText(value)
  const worded = kind === 'term' || kind === 'surface' || kind === 'version'
  return worded && typeof value === 'string' ? value : undefined
}

function atomList(atoms: unknown): string | undefined {
  const texts = ((atoms ?? []) as unknown[]).map(atomText)
  return texts.includes(undefined) ? undefined : texts.join(', ')
}

function dateText({ year, month, day }: PartialDate): string {
  return [year, month, day]
    .filter((part) => part != null)
    .map((part) => String(part).padStart(2, '0'))
    .join('-')
}

function valueText(
  value: unknown,
): { text: string; order?: 'before' | 'after' } | undefined {
  const { kind, value: held } = (value ?? {}) as Tagged
  if (kind === 'order') {
    const { relation, other } = held as { relation: string; other: unknown }
    const text = atomText(other)
    if (relation !== 'before' && relation !== 'after') return undefined
    return text === undefined ? undefined : { text, order: relation }
  }
  let text: string | undefined
  if (kind === 'measure') text = measureText(held)
  else if (kind === 'date') text = dateText(held as PartialDate)
  else if (kind === 'steps' && Array.isArray(held)) {
    text = held.map((step, index) => `${index + 1}. ${step}`).join('\n')
  } else if (kind === 'term' || kind === 'text' || kind === 'expression') {
    text = typeof held === 'string' ? held : undefined
  }
  return text === undefined ? undefined : { text }
}

const BOUNDS: Record<string, string | undefined> = {
  less_than: '<',
  at_most: '≤',
  greater_than: '>',
  at_least: '≥',
}

const HEDGES: readonly string[] = [
  'epistemic',
  'reported',
  'approximation',
  'generality',
  'bound',
] satisfies Hedge[]

function shownHolder(
  position: Holder | null | undefined,
): ShownStatement['holder'] {
  if (!position) return undefined
  const on = position.given_on ? dateText(position.given_on) : undefined
  return { name: position.holder, on }
}

function structuredStatement(
  claim: Record<string, unknown>,
): ShownStatement | undefined {
  const {
    subject,
    property,
    value,
    scope,
    qualifiers,
    polarity,
    qualification,
    bound_qualifiers,
    position,
    ...unknown
  } = claim
  if (Object.keys(unknown).length) return undefined
  if (polarity && polarity !== 'affirmed' && polarity !== 'negated') {
    return undefined
  }
  const about = atomList(property ? [subject, property] : [subject])
  const said = valueText(value)
  const limits = atomList(scope)
  const more = atomList(qualifiers)
  const bounds = ((bound_qualifiers ?? []) as string[]).map((b) => BOUNDS[b])
  const hedges = (qualification ?? []) as string[]
  if (
    about === undefined ||
    !said ||
    limits === undefined ||
    more === undefined ||
    bounds.includes(undefined) ||
    hedges.some((hedge) => !HEDGES.includes(hedge))
  ) {
    return undefined
  }
  const bounded = [...bounds, said.text].join(' ')
  return {
    text: said.order ? about : `${about}: ${bounded}`,
    order: said.order && { relation: said.order, other: said.text },
    negated: polarity === 'negated',
    hedges: hedges as Hedge[],
    scope: limits,
    qualifiers: more,
    holder: shownHolder(position as Holder | null | undefined),
  }
}

function statement(
  content: ClaimJson['content'],
): ShownStatement | null | undefined {
  if (!content) return null
  if (content.structured) return structuredStatement(content.structured)
  if (typeof content.free_text !== 'string') return undefined
  return {
    text: content.free_text,
    negated: false,
    hedges: [],
    scope: '',
    qualifiers: '',
    holder: shownHolder(content.position),
  }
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
  decimalMark = decimal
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
  const statements = stored.claims.map((claim) => statement(claim.content))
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
