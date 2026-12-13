// What the rendered markdown of the app may contain. The text comes from a model or an agent, so
// it is steered by whatever the model read: it may structure a reply, not build a page. No form
// controls, no `style` or `class` (the app's own classes could lay a fake overlay over the
// window), no images (the CSP blocks remote ones anyway), and external links only to http, https
// and mailto. Memory pointers use two fixed local fragments. Pure data, so `pnpm check:markdown`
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
 * (`withPointerLinks`); the page reads them on click.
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
] as const

/** The only targets a link may keep; only the two fixed memory fragments stay local. */
export const MARKDOWN_LINK_PATTERN =
  /^(?:https?:|mailto:|#memory-(?:page|missing)$)/i

/** Whether a clicked link may be handed to the system, as it is. */
export function isOpenableLink(href: string): boolean {
  return /^(?:https?:|mailto:)/i.test(href.trim())
}
