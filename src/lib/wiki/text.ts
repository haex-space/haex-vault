// The text of a wiki page made ready for rendering (spec 133, US1). haex-brain says which links and
// claims a text holds (`head.links`, `head.references`); this only finds the places to show them at,
// so a marker it does not know stays as typed. Pure, relative `.ts` imports only, so
// `scripts/check-wiki-text.ts` loads it.
import { escapeHtml, mapOutsideCode } from '../markdown/outsideCode.ts'
import { claimState, type ClaimEntry, type ClaimState } from './claims.ts'
import type { WikiHead } from './types.ts'

/** A piece of a page: Markdown to render, or an embedded claim that stands between two pieces. */
export type PagePart =
  { kind: 'markdown'; text: string } | { kind: 'claim'; id: string }

/** The text without the block of properties at its top, which the app shows on its own. */
export function withoutProperties(text: string): string {
  const lines = text.split('\n')
  if (lines[0]?.trimEnd() !== '---') return text
  const end = lines.findIndex(
    (line, index) => index > 0 && /^(?:---|\.\.\.)\s*$/.test(line),
  )
  return end < 0 ? text : lines.slice(end + 1).join('\n')
}

const ID = '[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}'
const EMBED_LINE = new RegExp(`^\\s*!\\[\\[claim:(${ID})\\]\\]\\s*$`)
const MARKERS = new RegExp(
  `\\{\\{claim:(${ID})\\}\\}|!?\\[\\[([^\\]\\n]*)\\]\\]`,
  'g',
)
/** Stands for an embedded claim until the text is cut; no keyboard writes this character. */
const CUT = '\uE000'

/**
 * `head` as pieces: links and claim marks written as HTML with the attributes the page reads on a
 * click, and embedded claims that stand alone on their line as pieces of their own. `explain` says
 * in words what a mark leads to.
 */
export function pageParts(
  head: WikiHead,
  entries: ReadonlyMap<string, ClaimEntry>,
  explain: (number: number | null, state: ClaimState) => string,
): PagePart[] {
  const pages = new Map(head.links.map((link) => [link.target, link.page]))
  const mark = (written: string): string | null => {
    const id = written.toLowerCase()
    const entry = entries.get(id)
    if (!entry) return null
    const state = claimState(entry.claim)
    const shown = [entry.number ?? '', state === 'ok' ? '' : '!'].join('')
    const title = escapeHtml(explain(entry.number, state))
    return `<sup><a href="#wiki-claim" data-wiki-claim="${escapeHtml(id)}" title="${title}">[${shown || '•'}]</a></sup>`
  }
  const link = (inner: string): string | null => {
    const bar = inner.indexOf('|')
    const written = (bar < 0 ? inner : inner.slice(0, bar)).trim()
    const alias = bar < 0 ? '' : inner.slice(bar + 1).trim()
    if (written.startsWith('claim:')) return mark(written.slice(6))
    const target = written.split('#')[0]!.trim()
    if (!pages.has(target)) return null
    const page = pages.get(target)
    const shown = escapeHtml(alias || written)
    return page
      ? `<a href="#wiki-page" data-wiki-page="${escapeHtml(page.id)}">${shown}</a>`
      : `<a href="#wiki-missing" data-wiki-missing="${escapeHtml(target)}">${shown}</a>`
  }
  const text = mapOutsideCode(
    withoutProperties(head.own_text ?? '').replaceAll(CUT, ''),
    (part) => {
      const embedded = EMBED_LINE.exec(part)?.[1]?.toLowerCase()
      if (embedded && entries.has(embedded)) return `${CUT}${embedded}${CUT}`
      return part.replace(
        MARKERS,
        (whole, claim: string | undefined, inner: string | undefined) =>
          (claim ? mark(claim) : link(inner ?? '')) ?? whole,
      )
    },
  )
  return text.split(CUT).flatMap((piece, index): PagePart[] => {
    if (index % 2 === 1) return [{ kind: 'claim', id: piece }]
    return piece.trim() ? [{ kind: 'markdown', text: piece }] : []
  })
}

/** The properties by key, the values of a list together. */
export function propertyRows(
  properties: WikiHead['properties'],
): { key: string; values: string[] }[] {
  const rows = new Map<string, string[]>()
  for (const { key, value } of properties) {
    rows.set(key, [...(rows.get(key) ?? []), value])
  }
  return [...rows].map(([key, values]) => ({ key, values }))
}
