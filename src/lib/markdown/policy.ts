// What the rendered markdown of the app may contain. The text comes from a model or an agent, so
// it is steered by whatever the model read: it may structure a reply, not build a page. No form
// controls, no `style` or `class` (the app's own classes could lay a fake overlay over the
// window), no images (the CSP blocks remote ones anyway), and external links only to http, https
// and mailto. Memory pointers and wiki links use fixed local fragments. Pure data, so `pnpm check:markdown`
// can read it without a DOM.

export const MARKDOWN_TAGS = [
  'a',
  'b',
  'blockquote',
  'br',
  'code',
  'del',
  'em',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'hr',
  'i',
  'li',
  'ol',
  'p',
  'pre',
  'span',
  'strong',
  'sub',
  'sup',
  'table',
  'tbody',
  'td',
  'th',
  'thead',
  'tr',
  'ul',
] as const

/**
 * `data-memory-page` and `data-memory-missing` mark the pointers of a memory page
 * (`withPointerLinks`), the `data-wiki-*` ones the links and claim marks of a wiki page
 * (`pageParser`); the page reads them on click.
 */
export const MARKDOWN_ATTRIBUTES = [
  'href',
  'title',
  'align',
  'colspan',
  'rowspan',
  'start',
  'data-memory-page',
  'data-memory-missing',
  'data-wiki-page',
  'data-wiki-missing',
  'data-wiki-trashed',
  'data-wiki-claim',
] as const

/** The only targets a link may keep; only the fixed memory and wiki fragments stay local. */
export const MARKDOWN_LINK_PATTERN =
  /^(?:https?:|mailto:|#memory-(?:page|missing)$|#wiki-(?:page|missing|claim)$)/i

/** Whether a clicked link may be handed to the system, as it is. */
export function isOpenableLink(href: string): boolean {
  return /^(?:https?:|mailto:)/i.test(href.trim())
}
