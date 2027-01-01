// Part of `pnpm check:wiki` (spec 133, US1): how the text of a page becomes pieces to render, and
// which claim carries which number and state.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  claimEntries,
  claimState,
  parsePartialDate,
} from '../src/lib/wiki/claims.ts'
import {
  pageParser,
  pageParts,
  propertyRows,
  withoutProperties,
} from '../src/lib/wiki/text.ts'
import type { WikiClaim, WikiHead } from '../src/lib/wiki/types.ts'

const ID = (n: number) => `00000000-0000-4000-8000-00000000000${n}`

function claim(n: number, more: Partial<WikiClaim> = {}): WikiClaim {
  return {
    id: ID(n),
    page: { id: ID(9), title: 'Iron' },
    type: 'measurement',
    status: 'integrated',
    recheck: false,
    resting: false,
    content: { free_text: `Claim ${n}` } as WikiClaim['content'],
    credibility: { level: 'high', independent_sources: 1 },
    freshness: { state: 'fresh', until: null },
    quotes: [],
    disagreements: [],
    ...more,
  }
}

function head(own_text: string | null, more: Partial<WikiHead> = {}): WikiHead {
  return {
    id: ID(8),
    at: '2026-12-30T10:00:00Z',
    author: { kind: 'user' },
    own_text,
    references: [],
    links: [],
    tags: [],
    properties: [],
    ...more,
  }
}

const reference = (n: number, embed = false, found: WikiClaim | null = null) =>
  ({
    claim_id: ID(n),
    embed,
    state: found ? 'present' : 'missing',
    claim: found,
  }) as const

const parts = (page: WikiHead, claims: WikiClaim[] = []) =>
  pageParts(page, claimEntries([page], claims))

/** The page as HTML, before it is sanitised. */
function rendered(page: WikiHead, claims: WikiClaim[] = []): string {
  const entries = claimEntries([page], claims)
  const parser = pageParser(
    page,
    entries,
    (n, state) => `${n} ${state}`,
    'in the "trash"',
  )
  return parts(page, claims)
    .map((part) =>
      part.kind === 'markdown' ? parser.parse(part.text, { async: false }) : '',
    )
    .join('')
}

const IRON = { links: [{ target: 'Iron', page: null }] }

test('a link leads to its page, and one without a page is told apart', () => {
  const page = head('See [[Iron]], [[Steel|the alloy]] and [[Iron#Rust]].', {
    links: [
      {
        target: 'Iron',
        page: { id: ID(1), title: 'Iron', kind: 'concept', trashed: false },
      },
      { target: 'Steel', page: null },
    ],
  })
  const text = rendered(page)
  assert.ok(text.includes(`data-wiki-page="${ID(1)}">Iron</a>`))
  assert.ok(text.includes(`data-wiki-page="${ID(1)}">Iron#Rust</a>`))
  assert.ok(text.includes('data-wiki-missing="Steel">the alloy</a>'))
})

test('a link to a page in the trash still leads there and says so', () => {
  const page = { id: ID(1), title: 'Iron', kind: 'concept', trashed: true }
  const links = [{ target: 'Iron', page }] as WikiHead['links']
  assert.ok(
    rendered(head('See [[Iron]].', { links })).includes(
      `data-wiki-page="${ID(1)}" data-wiki-trashed title="in the &quot;trash&quot;">Iron</a>`,
    ),
  )
})

test('a link in code or one the page does not hold stays as typed', () => {
  assert.equal(
    rendered(head('`[[Iron]]` and [[Copper]]', IRON)),
    '<p><code>[[Iron]]</code> and [[Copper]]</p>\n',
  )
  for (const code of [
    'A `span\n[[Iron]]\nof lines`.',
    'Text\n\n    [[Iron]]\n',
    '```\n[[Iron]]\n```',
  ])
    assert.ok(!rendered(head(code, IRON)).includes('data-wiki'), code)
})

test('a footnote stays as typed, while the target of a link is taken out', () => {
  const text = rendered(
    head(
      'Old[^1] and [new][n].\n\n[^1]: See [[Iron]].\n\n[n]: https://a.example',
      IRON,
    ),
  )
  assert.ok(text.includes('Old[^1]'), text)
  assert.ok(text.includes('[^1]: See <a href="#wiki-missing"'), text)
  assert.ok(text.includes('<a href="https://a.example">new</a>.'), text)
  assert.ok(!text.includes('[n]:'), text)
})

test('a link finds its target on the other side of an embedded claim', () => {
  const text = rendered(
    head(
      `Read [this][s].\n\n![[claim:${ID(1)}]]\n\nOr [that][s].\n\n[s]: https://a.example`,
      { references: [reference(1, true, claim(1))] },
    ),
  )
  assert.ok(text.includes('<a href="https://a.example">this</a>'), text)
  assert.ok(text.includes('<a href="https://a.example">that</a>'), text)
})

test('a code span of three backticks does not hide the links after it', () => {
  const page = head('```code``` here\n\n[[Iron]]', IRON)
  assert.ok(rendered(page).includes('data-wiki-missing="Iron"'))
})

test('brackets that are never closed are read in little time', () => {
  const started = performance.now()
  rendered(head('['.repeat(64_000), IRON))
  rendered(head('[[a '.repeat(16_000), IRON))
  assert.ok(performance.now() - started < 2_000)
})

test('the text of a link cannot bring markup of its own', () => {
  const page = head('[[Iron|<b title="x">]]', IRON)
  assert.ok(!rendered(page).includes('<b'))
})

test('marks are numbered in the order of the text, the same claim keeps its number', () => {
  const page = head(
    `A {{claim:${ID(2)}}} b {{claim:${ID(1)}}} c {{claim:${ID(2)}}}`,
    { references: [reference(2), reference(1), reference(2)] },
  )
  const text = rendered(page, [claim(1), claim(2)])
  assert.deepEqual(
    [...text.matchAll(/>\[(.*?)\]</g)].map((m) => m[1]),
    ['1', '2', '1'],
  )
})

test('a mark says when its claim cannot be relied on', () => {
  const page = head(`A {{claim:${ID(1)}}}`, { references: [reference(1)] })
  assert.ok(rendered(page).includes('title="1 missing">[1!]<'))
})

test('a definition of the text cannot turn the number of a mark into its own link', () => {
  const page = head(`A {{claim:${ID(1)}}}\n\n[1]: https://example.org`, {
    references: [reference(1)],
  })
  const text = rendered(page, [claim(1)])
  assert.ok(text.includes('>[1]</a></sup>'), text)
  assert.ok(!text.includes('example.org'), text)
})

test('an embedded claim alone on its line is a piece of its own', () => {
  const page = head(`Before\n\n![[claim:${ID(1)}]]\n\nAfter`, {
    references: [reference(1, true, claim(1))],
  })
  const found = parts(page)
  assert.deepEqual(
    found.map((part) => part.kind),
    ['markdown', 'claim', 'markdown'],
  )
  assert.deepEqual(found[1], { kind: 'claim', id: ID(1) })
})

test('an embed after code on its line, or inside code, is no piece of its own', () => {
  for (const text of [
    `Before \`code\` ![[claim:${ID(1)}]]`,
    `A \`span\n![[claim:${ID(1)}]]\nof lines\``,
    `\`\`\`\n![[claim:${ID(1)}]]\n\`\`\``,
  ]) {
    const page = head(text, { references: [reference(1, true, claim(1))] })
    assert.deepEqual(
      parts(page).map((part) => part.kind),
      ['markdown'],
      text,
    )
  }
})

test('an id in capitals is the same claim, and an embed inside a line has no number', () => {
  const id = 'abcdef00-0000-4000-8000-000000000001'
  const references = [
    { claim_id: id, embed: true, state: 'missing', claim: null } as const,
  ]
  const text = `- ![[claim:${id.toUpperCase()}]]`
  assert.ok(
    rendered(head(text, { references })).includes('title="null missing"'),
  )
})

test('properties are shown apart from the text', () => {
  assert.equal(withoutProperties('---\na: 1\n---\nText'), 'Text')
  assert.equal(withoutProperties('---\nno end'), '---\nno end')
  assert.deepEqual(
    propertyRows([
      { key: 'a', value: '1', position: 0 },
      { key: 'b', value: '2', position: 0 },
      { key: 'a', value: '3', position: 1 },
    ]),
    [
      { key: 'a', values: ['1', '3'] },
      { key: 'b', values: ['2'] },
    ],
  )
})

test('removed text renders nothing', () => {
  assert.deepEqual(parts(head(null)), [])
})

test('the worst thing about a claim is the one that is said', () => {
  const disagreements = [{ id: ID(5), other_claim: ID(6) }]
  assert.equal(claimState(null), 'missing')
  assert.equal(claimState(claim(1, { content: null })), 'removed')
  assert.equal(
    claimState(claim(1, { status: 'retired', disagreements })),
    'retired',
  )
  assert.equal(
    claimState(claim(1, { status: 'proposed', disagreements })),
    'proposed',
  )
  assert.equal(
    claimState(claim(1, { resting: true, disagreements })),
    'resting',
  )
  assert.equal(
    claimState(claim(1, { recheck: true, disagreements })),
    'disputed',
  )
  assert.equal(
    claimState(claim(1, { freshness: { state: 'expired', since: 'x' } })),
    'expired',
  )
  assert.equal(claimState(claim(1, { recheck: true })), 'recheck')
  assert.equal(claimState(claim(1)), 'ok')
})

test('a date is a year, a month or a day', () => {
  const date = (year: number, month: number | null, day: number | null) => ({
    year,
    month,
    day,
  })
  assert.deepEqual(parsePartialDate('2026'), date(2026, null, null))
  assert.deepEqual(parsePartialDate('2026-12'), date(2026, 12, null))
  assert.deepEqual(parsePartialDate('2026-12-30'), date(2026, 12, 30))
  assert.deepEqual(parsePartialDate('2028-02-29'), date(2028, 2, 29))
  for (const text of [
    '',
    '26',
    '2026-13',
    '30.12.2026',
    '2026-1',
    '2026-02-29',
  ])
    assert.equal(parsePartialDate(text), null, text)
})

test('claims the text does not reference follow, without a number', () => {
  const page = head('', { references: [reference(3)] })
  const entries = [...claimEntries([page], [claim(1), claim(3)]).values()]
  assert.deepEqual(
    entries.map(({ id, number }) => [id, number]),
    [
      [ID(3), 1],
      [ID(1), null],
    ],
  )
})
