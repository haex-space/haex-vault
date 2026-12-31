// A claim of the knowledge base in words (haex-brain spec 001, FR-016): used where the user decides
// about a claim and where the wiki shows it. Pure.

/** The `content` of a claim as `brain-kb` writes it. */
export interface ClaimContent {
  free_text?: string
  position?: Holder | null
  structured?: Record<string, unknown>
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

// Below, `undefined` means: this renderer cannot say all of it, so a decision about it is not offered.

type Tagged = { kind?: unknown; value?: unknown }

// Set by each call of `shownStatement`, which is synchronous.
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

/**
 * What a claim says; `null` when its content was removed, `undefined` when this renderer cannot
 * say all of it. `decimal` is the decimal mark of the language.
 */
export function shownStatement(
  content: ClaimContent | null,
  decimal = '.',
): ShownStatement | null | undefined {
  decimalMark = decimal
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
