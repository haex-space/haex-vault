// Part of `pnpm check:contacts` (spec 119, US4): what the "Merge duplicates" dialog sends.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  describeContact,
  duplicateCount,
  hasWork,
  type DuplicateContact,
  type DuplicatesOverview,
  expectedMerges,
  initialSelection,
  keptApart,
  mergeArgs,
  pairKey,
} from '../src/lib/contacts/duplicates.ts'

const contact = (id: string, name = id): DuplicateContact => ({
  id,
  name,
  phones: [],
  emails: [],
})

const OVERVIEW: DuplicatesOverview = {
  clear: [
    { winner: contact('a1'), losers: [contact('a2')] },
    { winner: contact('b1'), losers: [contact('b2'), contact('b3')] },
  ],
  uncertain: [
    { first: contact('c1'), second: contact('c2') },
    { first: contact('d1'), second: contact('d2') },
  ],
  heldBack: true,
}

test('every clear group starts ticked and no pair is decided', () => {
  const selection = initialSelection(OVERVIEW)
  assert.deepEqual(mergeArgs(OVERVIEW, selection), {
    groups: [
      { winner: 'a1', losers: ['a2'] },
      { winner: 'b1', losers: ['b2', 'b3'] },
    ],
    pairs: [],
    keepApart: [],
  })
  assert.deepEqual(keptApart(OVERVIEW, selection), [])
})

test('an unticked group and a pair set to merge change the arguments', () => {
  const winners = new Set(['b1'])
  const selection = {
    winners,
    pairs: { [pairKey('c1', 'c2')]: 'merge' as const },
  }
  assert.deepEqual(mergeArgs(OVERVIEW, selection), {
    groups: [{ winner: 'b1', losers: ['b2', 'b3'] }],
    pairs: [{ first: 'c1', second: 'c2' }],
    keepApart: [],
  })
})

test('a pair set to "two people" is remembered, not merged', () => {
  const selection = {
    winners: new Set<string>(),
    pairs: { [pairKey('d1', 'd2')]: 'apart' as const },
  }
  assert.deepEqual(mergeArgs(OVERVIEW, selection).pairs, [])
  assert.deepEqual(keptApart(OVERVIEW, selection), [
    { first: 'd1', second: 'd2' },
  ])
  assert.equal(hasWork(OVERVIEW, selection), true)
})

test('contacts that merge away count once, also when choices overlap', () => {
  const pair = (first: string, second: string) => ({ first, second })
  assert.equal(
    expectedMerges({
      groups: [
        { winner: 'a1', losers: ['a2'] },
        { winner: 'b1', losers: ['b2', 'b3'] },
      ],
      pairs: [pair('a2', 'b1'), pair('a1', 'b3'), pair('c1', 'c2')],
      keepApart: [pair('d1', 'd2')],
    }),
    5,
  )
})

test('nothing ticked and nothing decided is no work', () => {
  assert.equal(hasWork(OVERVIEW, { winners: new Set(), pairs: {} }), false)
})

test('the banner counts the contacts that would merge away and the pairs', () => {
  assert.equal(duplicateCount(OVERVIEW), 1 + 2 + 2)
})

test('a contact reads as name, numbers and addresses', () => {
  assert.equal(
    describeContact({
      ...contact('x', 'Ada'),
      phones: ['+49 1'],
      emails: ['a@b.c'],
    }),
    'Ada · +49 1 · a@b.c',
  )
  assert.equal(describeContact(contact('y', ''), 'No name'), 'No name')
})
