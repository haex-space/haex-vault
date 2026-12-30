import DOMPurify from 'dompurify'
import { marked } from 'marked'

import {
  MARKDOWN_ATTRIBUTES,
  MARKDOWN_LINK_PATTERN,
  MARKDOWN_TAGS,
} from './policy'

/** Markdown of a model or an agent as HTML the window may show (`./policy`). */
export function renderMarkdown(markdown: string): string {
  return DOMPurify.sanitize(
    marked.parse(markdown, { async: false, breaks: true }),
    {
      ALLOWED_TAGS: [...MARKDOWN_TAGS],
      ALLOWED_ATTR: [...MARKDOWN_ATTRIBUTES],
      ALLOWED_URI_REGEXP: MARKDOWN_LINK_PATTERN,
      ADD_URI_SAFE_ATTR: [
        'title',
        'align',
        'colspan',
        'rowspan',
        'start',
        'data-memory-page',
        'data-memory-missing',
        'data-wiki-page',
        'data-wiki-missing',
        'data-wiki-claim',
      ],
      ALLOW_DATA_ATTR: false,
      ALLOW_ARIA_ATTR: false,
    },
  )
}
