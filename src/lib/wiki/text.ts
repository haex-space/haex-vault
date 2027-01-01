// The text of a wiki page made ready for rendering (spec 133, US1). haex-brain says which links and
// claims a text holds (`head.links`, `head.references`); this only finds the places to show them at,
// so a marker it does not know stays as typed. The Markdown parser decides what is code. Pure,
// relative `.ts` imports only, so `scripts/check-wiki-text.ts` loads it.
import { Lexer, Marked, type Token } from 'marked'
import { escapeHtml } from '../markdown/escape.ts'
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
// No `[` inside a link: an opener that is never closed is given up at the next one.
const MARKER = new RegExp(
  `^(?:\\{\\{claim:(${ID})\\}\\}|!?\\[\\[([^\\[\\]\\n]*)\\]\\])`,
)
const MARKER_START = /!?\[\[|\{\{claim:/

/**
 * Markdown as pages are written in it. A footnote (`[^1]: …`) stays as typed: read as the target of
 * a link, as plain Markdown does, its words would be gone.
 */
export function wikiMarkdown(): Marked {
  return new Marked({
    tokenizer: {
      def: (source) => (/^ {0,3}\[\^/.test(source) ? undefined : false),
    },
  })
}

/** Whether `line` of a paragraph stands in a code span that goes over several lines. */
const inCodeSpan = (paragraph: Token, line: string) =>
  ('tokens' in paragraph ? (paragraph.tokens ?? []) : []).some(
    (token) => token.type === 'codespan' && token.raw.includes(line),
  )

/** `head` as pieces: an embedded claim that stands alone on its line is a piece of its own. */
export function pageParts(
  head: WikiHead,
  entries: ReadonlyMap<string, ClaimEntry>,
): PagePart[] {
  const parts: PagePart[] = []
  let text = ''
  const cut = () => {
    if (text.trim()) parts.push({ kind: 'markdown', text })
    text = ''
  }
  const own = withoutProperties(head.own_text ?? '')
  for (const block of wikiMarkdown().lexer(own)) {
    if (block.type !== 'paragraph') {
      text += block.raw
      continue
    }
    for (const line of block.raw.split(/(?<=\n)/)) {
      const id = EMBED_LINE.exec(line)?.[1]?.toLowerCase()
      if (id && entries.has(id) && !inCodeSpan(block, line.trim())) {
        cut()
        parts.push({ kind: 'claim', id })
      } else {
        text += line
      }
    }
  }
  cut()
  return parts
}

/**
 * The Markdown parser for the text of `head`: it writes links and claim marks as HTML with the
 * attributes the page reads on a click. `explain` says in words what a mark leads to, `inTrash` that
 * a link leads to a page in the trash. Every piece knows the link targets (`[name]: https://…`) of the whole text, wherever an embed cut it.
 */
export function pageParser(
  head: WikiHead,
  entries: ReadonlyMap<string, ClaimEntry>,
  explain: (number: number | null, state: ClaimState) => string,
  inTrash: string,
): Marked {
  const { links } = wikiMarkdown().lexer(withoutProperties(head.own_text ?? ''))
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
    const trashed = page?.trashed
      ? ` data-wiki-trashed title="${escapeHtml(inTrash)}"`
      : ''
    return page
      ? `<a href="#wiki-page" data-wiki-page="${escapeHtml(page.id)}"${trashed}>${shown}</a>`
      : `<a href="#wiki-missing" data-wiki-missing="${escapeHtml(target)}">${shown}</a>`
  }
  return wikiMarkdown().use({
    hooks: {
      provideLexer: () => (source, options) => {
        const lexer = new Lexer(options)
        Object.assign(lexer.tokens.links, links)
        return lexer.lex(source)
      },
    },
    extensions: [
      {
        name: 'wikiMarker',
        level: 'inline',
        start(source) {
          const at = source.search(MARKER_START)
          return at < 0 ? undefined : at
        },
        tokenizer(source) {
          // A link cannot stand inside the words of another one.
          if (this.lexer.state.inLink) return undefined
          const found = MARKER.exec(source)
          if (!found) return undefined
          const [raw, claim, inner] = found
          const html = claim ? mark(claim) : link(inner ?? '')
          return html === null ? undefined : { type: 'wikiMarker', raw, html }
        },
        renderer: (token) => String(token.html),
      },
    ],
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
