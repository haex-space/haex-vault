// The question before a decision about the knowledge base shows words, not ids
// (`src/lib/brain/decisionPreview.ts`).
import assert from 'node:assert/strict'
import test from 'node:test'
import {
  isBrainDecision,
  shownDisagreement,
  type DisagreementJson,
} from '../src/lib/brain/decisionPreview.ts'

const open: DisagreementJson = {
  status: 'open',
  decision: null,
  decision_reason: null,
  settled_at: null,
  reason: 'different_values',
  explanation: null,
  claims: [
    {
      id: 'one',
      page: { title: 'Pendel' },
      content: { free_text: 'Es wiegt ein halbes Kilo.' },
      quotes: [{ text: 'm = 0,50 kg', source: { locator: 'a.txt' } }],
    },
    {
      id: 'two',
      page: { title: 'Pendel' },
      content: {
        structured: {
          subject: { kind: 'surface', value: 'Pendel' },
          property: { kind: 'term', value: 'mass' },
          value: { kind: 'measure', value: { value: 0.7, unit: 'kg' } },
        },
      },
      quotes: [{ text: null, source: { locator: 'b.txt' } }, {}],
    },
  ],
}

test('the trusted claim is named by its letter and shown with its source', () => {
  const shown = shownDisagreement(
    { decision: 'trust', claimId: 'two', reason: 'gewogen' },
    open,
  )
  assert.ok(shown)
  assert.deepEqual(shown.next, {
    kind: 'trust',
    letter: 'B',
    position: undefined,
    reason: 'gewogen',
  })
  assert.equal(shown.claims[1]?.statement?.text, 'Pendel, mass: 0.7 kg')
  assert.equal(shown.claims[1]?.trusted, true)
  assert.deepEqual(shown.claims[1]?.quotes, [null, null])
  assert.equal(shown.previous, null)
})

test('numbers carry the decimal mark of the language', () => {
  const shown = shownDisagreement({ decision: 'hold_both' }, open, ',')
  assert.equal(shown?.claims[1]?.statement?.text, 'Pendel, mass: 0,7 kg')
})

test('a correction shows the decision it replaces', () => {
  const shown = shownDisagreement(
    { decision: 'hold_both', reason: 'neu gemessen' },
    {
      ...open,
      status: 'decided',
      decision: { kind: 'trust', claim: 'one' },
      decision_reason: 'gewogen',
      settled_at: '2026-12-28T10:00:00Z',
    },
  )
  assert.equal(shown?.previous?.letter, 'A')
  assert.equal(shown?.previous?.reason, 'gewogen')
  const dismissed = shownDisagreement(
    { decision: 'hold_both' },
    { ...open, status: 'dismissed_as_false_alarm' },
  )
  assert.equal(dismissed?.previous?.kind, 'false_alarm')
})

test('a call that trusts a claim of neither side shows nothing to approve', () => {
  assert.equal(
    shownDisagreement({ decision: 'trust', claimId: 'three' }, open),
    undefined,
  )
})

test('only the user decisions get the preview', () => {
  assert.ok(isBrainDecision('brain_decide'))
  assert.ok(!isBrainDecision('brain_ask'))
})

const claimB = (content: DisagreementJson['claims'][number]['content']) => {
  const [first, second] = open.claims
  return { ...open, claims: [first!, { ...second!, content }] }
}
const mass = open.claims[1]!.content!.structured!

test('what changes the meaning of a claim is shown', () => {
  const shown = shownDisagreement(
    { decision: 'hold_both' },
    claimB({
      structured: {
        ...mass,
        value: {
          kind: 'measure',
          value: { value: 5, unit: 'kg', uncertainty: 0.1 },
        },
        polarity: 'negated',
        bound_qualifiers: ['less_than'],
        qualification: ['epistemic'],
        qualifiers: [{ kind: 'surface', value: 'trocken' }],
        scope: [{ kind: 'version', value: '2.0' }],
        position: { holder: 'Zoe', given_on: { year: 2020, month: 3 } },
      },
    }),
  )
  assert.deepEqual(shown?.claims[1]?.statement, {
    text: 'Pendel, mass: < 5 ± 0.1 kg',
    order: undefined,
    negated: true,
    hedges: ['epistemic'],
    scope: '2.0',
    qualifiers: 'trocken',
    holder: { name: 'Zoe', on: '2020-03' },
  })
  const ordered = shownDisagreement(
    { decision: 'hold_both' },
    claimB({
      structured: {
        subject: { kind: 'surface', value: 'Lauf' },
        value: {
          kind: 'order',
          value: {
            relation: 'before',
            other: { kind: 'surface', value: 'Test' },
          },
        },
      },
    }),
  )
  assert.deepEqual(ordered?.claims[1]?.statement?.order, {
    relation: 'before',
    other: 'Test',
  })
})

test('a claim that cannot be shown in full is not approved', () => {
  for (const extra of [
    { unheard_of: 1 },
    { value: { kind: 'unheard_of', value: 'x' } },
    { qualification: ['unheard_of'] },
  ]) {
    const stored = claimB({ structured: { ...mass, ...extra } })
    assert.equal(
      shownDisagreement({ decision: 'hold_both' }, stored),
      undefined,
    )
  }
})

test('removed content is said to be gone and cannot be trusted', () => {
  const stored = claimB(null)
  const held = shownDisagreement({ decision: 'hold_both' }, stored)
  assert.equal(held?.claims[1]?.statement, null)
  const trust = { decision: 'trust', claimId: 'two' }
  assert.equal(shownDisagreement(trust, stored), undefined)
})

test('an id spelled another way names the same claim', () => {
  for (const claimId of ['TWO', '{two}', 'urn:uuid:two', 't-wo']) {
    const shown = shownDisagreement({ decision: 'trust', claimId }, open)
    assert.equal(shown?.next.letter, 'B', claimId)
  }
})
