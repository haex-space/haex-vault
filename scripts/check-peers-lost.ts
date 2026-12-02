// Part of `pnpm check:peers-lost` (spec 105, FR-007): when the devices view tells the person that
// their devices cannot find each other.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import {
  PEERS_LOST_AFTER_MS,
  peersLost,
  type PeerFacts,
} from '../src/lib/sync/peersLost.ts'

const MINUTE = 60_000
const START = 1_800_000_000_000

const own: PeerFacts = {
  isCurrent: true,
  online: false,
  lastSeen: null,
  problem: null,
}
const other = (facts: Partial<PeerFacts> = {}): PeerFacts => ({
  isCurrent: false,
  online: false,
  lastSeen: null,
  problem: null,
  ...facts,
})

test('there is no hint within ten minutes of the session start', () => {
  assert.equal(peersLost([own, other()], START + 9 * MINUTE, START), false)
  assert.equal(
    peersLost([own, other()], START + PEERS_LOST_AFTER_MS, START),
    false,
    'ten minutes exactly is not over ten minutes',
  )
})

test('the hint shows when a peer was never seen and the session is older than ten minutes', () => {
  assert.equal(
    peersLost([own, other()], START + PEERS_LOST_AFTER_MS + 1, START),
    true,
  )
})

test('no hint while another device without a problem is online', () => {
  const now = START + 30 * MINUTE
  assert.equal(
    peersLost([own, other(), other({ online: true })], now, START),
    false,
  )
})

test('a device seen within ten minutes keeps the hint away, whatever the session start', () => {
  const now = START + 30 * MINUTE
  assert.equal(
    peersLost([own, other({ lastSeen: now - 5 * MINUTE })], now, START),
    false,
  )
  assert.equal(
    peersLost([own, other({ lastSeen: now - 11 * MINUTE })], now, START),
    true,
  )
})

test('the later of the last seen time and the session start counts', () => {
  // Seen long before the session: the session start is later, so the clock starts there.
  const now = START + 5 * MINUTE
  assert.equal(
    peersLost([own, other({ lastSeen: START - 60 * MINUTE })], now, START),
    false,
  )
})

test('every other device must be out of reach for the hint', () => {
  const now = START + 30 * MINUTE
  const gone = other({ lastSeen: now - 20 * MINUTE })
  const recent = other({ lastSeen: now - 2 * MINUTE })
  assert.equal(peersLost([own, gone, recent], now, START), false)
  assert.equal(peersLost([own, gone, gone], now, START), true)
})

test('a vault of one device has nothing to lose', () => {
  assert.equal(peersLost([own], START + 60 * MINUTE, START), false)
  assert.equal(peersLost([], START + 60 * MINUTE, START), false)
})

test('a device with a problem is not one that is not found', () => {
  const now = START + 30 * MINUTE
  assert.equal(
    peersLost([own, other({ problem: 'incompatible_version' })], now, START),
    false,
    'its own notice says what is wrong',
  )
  assert.equal(
    peersLost([own, other({ problem: 'duplicate' }), other()], now, START),
    true,
    'a second device without a problem that is out of reach still counts',
  )
})
