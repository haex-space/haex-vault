// What the wiki commands answer (`src-tauri/src/brain/wiki.rs`): the JSON views of `brain-kb`,
// as far as the app reads them.
import type { WikiRefusal } from '../../types/bindings/WikiRefusal.ts'
import type { PartialDate } from './claims.ts'
import type { ClaimContent } from '../brain/statement.ts'

export interface WikiPageRef {
  id: string
  title: string
  kind: 'concept' | 'frame' | 'definition' | 'overview'
  /** In the trash: it is only shown and can be restored. */
  trashed: boolean
}

/** A wiki by the name of its expert, with its pages by title. */
export interface Wiki {
  id: string
  name: string
  pages: WikiPageRef[]
}

export type CredibilityLevel = 'unrated' | 'low' | 'medium' | 'high'

export interface WikiQuote {
  id: string
  /** `null` when the license of the source forbids showing it. */
  text: string | null
  excerpt: { text: string | null }
  page: number | null
  source: { id: string; locator: string; rating: CredibilityLevel }
  version: { retrieved_at: string }
}

export interface WikiClaim {
  id: string
  page: { id: string; title: string }
  type: string
  status: 'proposed' | 'integrated' | 'disagreeing' | 'retired'
  recheck: boolean
  /** Its page is in the trash, so nothing uses it. */
  resting: boolean
  /** `null` when it was removed permanently or is withheld. */
  content: ClaimContent | null
  credibility: { level: CredibilityLevel; independent_sources: number }
  freshness:
    | { state: 'fresh'; until: string | null }
    | { state: 'expired'; since: string }
  /** A quote that was removed permanently comes as `{ removed }`. */
  quotes: (WikiQuote | { removed: unknown })[]
  disagreements: { id: string; other_claim: string }[]
}

/** A disagreement with both of its claims in full. */
export interface WikiDisagreement {
  id: string
  reason: 'different_values' | 'opposite_statements' | 'suggested' | 'unclear'
  /** The words of the model that found it. */
  explanation: string | null
  claims: WikiClaim[]
}

export interface WikiReference {
  claim_id: string
  embed: boolean
  state: 'present' | 'missing'
  claim: WikiClaim | null
}

export interface WikiLink {
  target: string
  /** `null` while no page has that title. */
  page: WikiPageRef | null
}

/** A version of a page's text that no other version replaced. */
export interface WikiHead {
  id: string
  at: string
  author: { kind: 'user' | 'code' | 'model'; ref?: string }
  /** `null` when it was removed permanently. */
  own_text: string | null
  references: WikiReference[]
  links: WikiLink[]
  tags: string[]
  properties: { key: string; value: string; position: number }[]
}

/** One version of a page's text, as the history lists it. */
export interface WikiVersion {
  id: string
  /** The versions it follows; more than one ended a conflict. */
  parents: string[]
  at: string
  author: WikiHead['author']
  reason: string
  own_text: string | null
}

/** What a command that writes answers: a refusal is an answer, not an error. */
export type WikiAnswer<T> =
  (T & { refused?: undefined }) | { refused: WikiRefusal }

/** A statement the user offers as knowledge, with the quote it rests on. */
export interface WikiStatement {
  wiki: string
  page: string
  type: string
  text: string
  source: string
  quote: string
  language: string
  /** Who says it. */
  holder: string
  /** `null` when unknown. */
  givenOn: PartialDate | null
}

export interface WikiPage {
  page: WikiPageRef
  /** The name of the wiki. */
  wiki: string | null
  conflict: boolean
  /** Newest first; empty while the page has no text. */
  heads: WikiHead[]
  backlinks: { page: WikiPageRef }[]
  unlinked_mentions: WikiPageRef[]
  claims: WikiClaim[]
}

/** A page in the trash. */
export interface WikiTrashedPage {
  page: WikiPageRef
  wiki: string | null
  at: string
}

/** A page that links to another one. */
export interface WikiEdge {
  from: string
  to: string
}

/** The tags and properties of all wikis, each with its number of pages. */
export interface WikiLabels {
  tags: { tag: string; pages: number }[]
  properties: { key: string; value: string; pages: number }[]
}

export interface WikiHits {
  pages: { page: WikiPageRef; kind: 'filter' | 'title' | 'own_text' }[]
  claims: WikiClaim[]
}
