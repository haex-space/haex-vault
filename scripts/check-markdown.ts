// `pnpm check:markdown` (#1336, SEC-2): what the rendered markdown of a model or an agent may
// contain, and that the window has nothing else that renders it. Pure modules, loaded with Node
// type-stripping; the sanitizer itself needs a DOM, so its allow-list is checked as data.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import {
  isOpenableLink,
  MARKDOWN_ATTRIBUTES,
  MARKDOWN_LINK_PATTERN,
  MARKDOWN_TAGS,
} from '../src/lib/markdown/policy.ts'

function source(path: string): string {
  return readFileSync(new URL(`../${path}`, import.meta.url), 'utf8')
}

test('the allow-list holds no form control, no style and no way to build a page', () => {
  const tags: readonly string[] = MARKDOWN_TAGS
  for (const forbidden of [
    'form',
    'input',
    'button',
    'select',
    'textarea',
    'style',
    'script',
    'iframe',
    'img',
    'svg',
    'math',
    'link',
    'meta',
    'base',
    'object',
    'embed',
  ]) {
    assert.ok(!tags.includes(forbidden), `${forbidden} is allowed`)
  }
  const attributes: readonly string[] = MARKDOWN_ATTRIBUTES
  for (const forbidden of ['style', 'class', 'id', 'src', 'action', 'target']) {
    assert.ok(!attributes.includes(forbidden), `${forbidden} is allowed`)
  }
  assert.ok(!attributes.some((name) => name.startsWith('on')))
})

test('external links can open and memory pointers keep only fixed local fragments', () => {
  for (const href of [
    'https://example.org/a?b=c',
    'http://example.org',
    'mailto:me@example.org',
    'HTTPS://EXAMPLE.ORG',
  ]) {
    assert.ok(MARKDOWN_LINK_PATTERN.test(href), href)
    assert.ok(isOpenableLink(href), href)
  }
  for (const href of [
    '#memory-page',
    '#memory-missing',
    '#wiki-page',
    '#wiki-missing',
    '#wiki-claim',
  ]) {
    assert.ok(MARKDOWN_LINK_PATTERN.test(href), href)
    assert.ok(!isOpenableLink(href), href)
  }
  for (const href of [
    'javascript:alert(1)',
    'data:text/html,<p>',
    'file:///etc/passwd',
    'tauri://localhost/',
    'haex-ext://localhost/x',
    'blob:null/1',
    '//example.org',
    '/relative',
    '#',
    '#memory-other',
    '#wiki-other',
    '',
  ]) {
    assert.ok(!MARKDOWN_LINK_PATTERN.test(href), href)
    assert.ok(!isOpenableLink(href), href)
  }
})

test('only the shared renderer sanitizes markdown', () => {
  for (const view of [
    'src/components/chat/MessageList.vue',
    'src/components/settings/agentMemory/MemoryPageView.vue',
    'src/components/wiki/PageText.vue',
  ]) {
    const text = source(view)
    assert.ok(!text.includes('dompurify'), `${view} sanitizes on its own`)
    assert.ok(!text.includes("from 'marked'"), `${view} parses on its own`)
    assert.ok(text.includes('~/lib/markdown/render'), view)
    assert.ok(text.includes('openMarkdownLink'), `${view} lets links navigate`)
  }
  const renderer = source('src/lib/markdown/render.ts')
  assert.match(
    renderer,
    /ADD_URI_SAFE_ATTR: \[[\s\S]*'title',[\s\S]*'align',[\s\S]*'colspan',[\s\S]*'rowspan',[\s\S]*'start',[\s\S]*'data-memory-page',[\s\S]*'data-memory-missing'[\s\S]*\]/,
  )
})

test('the policy of the window refuses every form target', () => {
  const config = JSON.parse(source('src-tauri/tauri.conf.json'))
  for (const key of ['csp', 'devCsp']) {
    assert.equal(
      config.app.security[key]['form-action'],
      "'none'",
      `${key} lacks form-action`,
    )
  }
})
