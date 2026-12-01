// Part of `pnpm check:onboarding` (spec 001 US4, FR-004): which vault the start page's dropdown shows.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  choiceAfterChange,
  formatLastUsed,
  mostRecentName,
} from '../src/lib/onboarding/instanceChoice.ts'

const old = { name: 'old', lastAccess: 1_000 }
const newer = { name: 'newer', lastAccess: 2_000 }
const never = { name: 'never', lastAccess: 0 }

test('the most recently used vault is chosen, whatever the list order', () => {
  assert.equal(mostRecentName([old, newer, never]), 'newer')
  assert.equal(mostRecentName([newer, old]), 'newer')
})

test('a vault never opened loses against any opened one but is chosen alone', () => {
  assert.equal(mostRecentName([never, old]), 'old')
  assert.equal(mostRecentName([never]), 'never')
})

test('no vault means no choice', () => {
  assert.equal(mostRecentName([]), null)
  assert.equal(choiceAfterChange([], 'old'), null)
})

test('a choice that is still listed stays, even when another vault is newer', () => {
  assert.equal(choiceAfterChange([old, newer], 'old'), 'old')
})

test('a choice that left the list falls back to the most recently used vault', () => {
  assert.equal(choiceAfterChange([old, newer], 'gone'), 'newer')
  assert.equal(choiceAfterChange([old, newer], null), 'newer')
})

test('the last use prints as DD.MM.YYYY HH:MM in the device zone, padded', () => {
  assert.equal(
    formatLastUsed(new Date(2026, 0, 5, 3, 7).getTime()),
    '05.01.2026 03:07',
  )
  assert.equal(
    formatLastUsed(new Date(2026, 11, 31, 23, 59).getTime()),
    '31.12.2026 23:59',
  )
})
