// Part of `pnpm check:wiki` (spec 133, US1): the places of the app, its header, and that every text
// the app builds the key of exists in both languages.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { STATEMENT_TYPES } from '../src/lib/wiki/claims.ts'
import { wikiHeader, wikiHeaderCommand } from '../src/lib/wiki/header.ts'
import { pagePath, WIKI_LOCATIONS } from '../src/lib/wiki/registry.ts'
import { headerProblems } from '../src/lib/wm/headerChecks.ts'

function message(locale: 'de' | 'en', key: string): unknown {
  const messages = JSON.parse(
    readFileSync(
      new URL(`../src/i18n/locales/${locale}.json`, import.meta.url),
      'utf8',
    ),
  )
  return key
    .split('.')
    .reduce((node, part) => (node as Record<string, unknown>)?.[part], messages)
}

test('a path carries the id of a page and nothing else', () => {
  assert.equal(pagePath('abc'), '/page/abc')
  assert.deepEqual(
    WIKI_LOCATIONS.map(({ pattern }) => pattern),
    ['', 'page/:id', 'page/:id/edit', 'page/:id/history', 'graph/:id', 'trash'],
  )
})

test('every text whose key is built exists in both languages', () => {
  const states = [
    'missing',
    'removed',
    'retired',
    'proposed',
    'resting',
    'disputed',
    'expired',
  ]
  const keys = [
    ...WIKI_LOCATIONS.map(({ titleKey }) => titleKey),
    ...[...states, 'recheck'].flatMap((state) => [
      `wiki.claim.state.${state}`,
      `wiki.text.markState.${state}`,
    ]),
    ...['title_taken', 'too_long', 'raw_html', 'nested_property'].map(
      (kind) => `wiki.refused.${kind}`,
    ),
    ...['duplicate_property', 'malformed_properties'].map(
      (kind) => `wiki.refused.${kind}`,
    ),
    ...['name_missing', 'not_a_property', 'malformed_list'].map(
      (kind) => `wiki.refused.${kind}`,
    ),
    ...['tag', 'property'].map((kind) => `wiki.label.${kind}`),
    'wiki.refused.source_not_permitted',
    'wiki.refused.not_integrated',
    'wiki.refused.title_not_linkable',
    'wiki.refused.title_earlier',
    'wiki.refused.title_in_trash',
    'wiki.refused.page_in_trash',
    'wiki.trash.draft',
    ...['firstText', 'outdated', 'merging'].map((n) => `wiki.editor.${n}`),
    ...STATEMENT_TYPES.map((type) => `settings.knowledge.claimTypes.${type}`),
    ...['source', 'quote', 'validation', 'duplicate', 'frame'].map(
      (check) => `wiki.refused.check.${check}`,
    ),
    ...['user', 'model', 'code'].map((kind) => `wiki.page.author.${kind}`),
    ...['unrated', 'low', 'medium', 'high'].map(
      (level) => `chat.permission.knowledge.level.${level}`,
    ),
    ...['different_values', 'opposite_statements', 'suggested', 'unclear'].map(
      (reason) => `chat.permission.knowledge.reason.${reason}`,
    ),
  ]
  for (const locale of ['de', 'en'] as const) {
    for (const key of keys)
      assert.equal(typeof message(locale, key), 'string', `${locale}: ${key}`)
  }
})

test('the header holds the sidebar button and the search', () => {
  const header = wikiHeader({ sidebarVisible: true, query: 'iron' }, (k) => k)
  assert.deepEqual(headerProblems(header), [])
  assert.deepEqual(
    [
      ...(header.start ?? []),
      ...(header.center ?? []),
      ...(header.end ?? []),
    ].map(({ id }) => id),
    ['sidebar', 'q', 'add'],
  )
})

test('events of the header become commands, unknown ones do nothing', () => {
  assert.deepEqual(wikiHeaderCommand({ id: 'add', kind: 'click' }), {
    kind: 'add',
  })
  assert.deepEqual(wikiHeaderCommand({ id: 'sidebar', kind: 'toggle' }), {
    kind: 'sidebar',
  })
  assert.deepEqual(
    wikiHeaderCommand({ id: 'q', kind: 'input', value: 'iron' }),
    { kind: 'search', text: 'iron' },
  )
  assert.equal(wikiHeaderCommand({ id: 'other', kind: 'click' }), null)
})
