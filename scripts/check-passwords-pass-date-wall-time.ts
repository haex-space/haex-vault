// Part of `pnpm check:passwords` (spec 092-wallet-passes, FR-002, T025): the conversions between the
// wall clock of a place and a UTC instant (src/lib/passwords/passDate.ts), including the gap and the
// repeated hour of the daylight saving changes, and what tells entries apart.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  formatStart,
  instantToWallTime,
  wallTimeToInstant,
  whenText,
} from '../src/lib/passwords/passDate.ts'
import { LONDON, BERLIN, NEW_YORK } from './lib/pass-date-zones.ts'

test('wallTimeToInstant: the wall clock of the place becomes a UTC instant', () => {
  assert.equal(
    wallTimeToInstant('2026-11-14T20:00', LONDON),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T21:00', BERLIN),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-07-14T22:00', BERLIN),
    '2026-07-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T15:00', NEW_YORK),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T22:00', '+02:00'),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T14:30', '-05:30'),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T20:00', 'UTC'),
    '2026-11-14T20:00:00.000Z',
  )
})

test('wallTimeToInstant: an unknown zone counts as UTC and never throws', () => {
  assert.equal(
    wallTimeToInstant('2026-11-14T20:00', 'Nowhere/Land'),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T20:00', ''),
    '2026-11-14T20:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-14T20:00', null),
    '2026-11-14T20:00:00.000Z',
  )
})

test('wallTimeToInstant: text that is no wall clock reading is null', () => {
  for (const text of [
    '',
    'noon',
    '2026-11-14',
    '2026-11-14 20:00',
    '2026-11-14T20:00:00.000Z',
    '2026-11-14T24:00',
    '2026-11-14T20:60',
    '2026-02-30T10:00',
    '2026-13-01T10:00',
  ]) {
    assert.equal(wallTimeToInstant(text, LONDON), null, text)
  }
})

test('wallTimeToInstant: a reading in the gap of the spring change is the first instant after it', () => {
  // Berlin: 02:00 to 03:00 does not exist on 2026-03-29 (the change is at 01:00 UTC).
  for (const wall of [
    '2026-03-29T02:00',
    '2026-03-29T02:30',
    '2026-03-29T02:59',
  ]) {
    assert.equal(
      wallTimeToInstant(wall, BERLIN),
      '2026-03-29T01:00:00.000Z',
      wall,
    )
  }
  assert.equal(
    wallTimeToInstant('2026-03-29T01:59', BERLIN),
    '2026-03-29T00:59:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-03-29T03:00', BERLIN),
    '2026-03-29T01:00:00.000Z',
  )
  // New York: 02:00 to 03:00 does not exist on 2026-03-08 (the change is at 07:00 UTC).
  for (const wall of [
    '2026-03-08T02:00',
    '2026-03-08T02:30',
    '2026-03-08T02:59',
  ]) {
    assert.equal(
      wallTimeToInstant(wall, NEW_YORK),
      '2026-03-08T07:00:00.000Z',
      wall,
    )
  }
  assert.equal(
    wallTimeToInstant('2026-03-08T01:59', NEW_YORK),
    '2026-03-08T06:59:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-03-08T03:00', NEW_YORK),
    '2026-03-08T07:00:00.000Z',
  )
})

test('wallTimeToInstant: a reading that occurs twice in the autumn change is the earlier one', () => {
  // Berlin: 02:00 to 03:00 happens twice on 2026-10-25 (the change is at 01:00 UTC).
  assert.equal(
    wallTimeToInstant('2026-10-25T02:00', BERLIN),
    '2026-10-25T00:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-10-25T02:30', BERLIN),
    '2026-10-25T00:30:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-10-25T01:59', BERLIN),
    '2026-10-24T23:59:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-10-25T03:00', BERLIN),
    '2026-10-25T02:00:00.000Z',
  )
  // New York: 01:00 to 02:00 happens twice on 2026-11-01 (the change is at 06:00 UTC).
  assert.equal(
    wallTimeToInstant('2026-11-01T01:00', NEW_YORK),
    '2026-11-01T05:00:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-01T01:30', NEW_YORK),
    '2026-11-01T05:30:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-01T00:59', NEW_YORK),
    '2026-11-01T04:59:00.000Z',
  )
  assert.equal(
    wallTimeToInstant('2026-11-01T02:00', NEW_YORK),
    '2026-11-01T07:00:00.000Z',
  )
})

test('instantToWallTime: the wall clock of the place, and null for no instant', () => {
  assert.equal(
    instantToWallTime('2026-11-14T20:00:00.000Z', BERLIN),
    '2026-11-14T21:00',
  )
  assert.equal(
    instantToWallTime('2026-07-14T20:00:00.000Z', BERLIN),
    '2026-07-14T22:00',
  )
  assert.equal(
    instantToWallTime('2026-11-14T20:00:00.000Z', NEW_YORK),
    '2026-11-14T15:00',
  )
  assert.equal(
    instantToWallTime('2026-11-14T20:00:00.000Z', '+02:00'),
    '2026-11-14T22:00',
  )
  assert.equal(
    instantToWallTime('2026-11-14T23:30:00.000Z', 'Asia/Tokyo'),
    '2026-11-15T08:30',
  )
  assert.equal(
    instantToWallTime('2026-11-14T20:00:00.000Z', 'Nowhere/Land'),
    '2026-11-14T20:00',
  )
  assert.equal(
    instantToWallTime('2026-03-29T00:59:00.000Z', BERLIN),
    '2026-03-29T01:59',
  )
  assert.equal(
    instantToWallTime('2026-03-29T01:00:00.000Z', BERLIN),
    '2026-03-29T03:00',
  )
  assert.equal(
    instantToWallTime('2026-10-25T00:30:00.000Z', BERLIN),
    '2026-10-25T02:30',
  )
  assert.equal(
    instantToWallTime('2026-10-25T01:30:00.000Z', BERLIN),
    '2026-10-25T02:30',
  )
  assert.equal(instantToWallTime('yesterday', BERLIN), null)
  assert.equal(instantToWallTime('', BERLIN), null)
})

test('the two conversions round-trip for every reading the clock shows once', () => {
  const zones = [
    LONDON,
    BERLIN,
    NEW_YORK,
    'Asia/Kolkata',
    'Pacific/Auckland',
    '+02:00',
    '-05:30',
    'UTC',
  ]
  // Every 15 minutes over the weeks around the four changes.
  for (const zone of zones) {
    for (const [from, to] of [
      [Date.UTC(2026, 2, 6), Date.UTC(2026, 2, 31)],
      [Date.UTC(2026, 9, 23), Date.UTC(2026, 10, 3)],
    ] as const) {
      for (let at = from; at < to; at += 15 * 60 * 1000) {
        const instant = new Date(at).toISOString()
        const wall = instantToWallTime(instant, zone)
        assert.ok(wall, `${zone} ${instant}`)
        const back = wallTimeToInstant(wall, zone)
        assert.ok(back, `${zone} ${wall}`)
        // Where the clock shows a reading twice, the first reading wins; otherwise it is the same instant.
        assert.ok(Date.parse(back) <= at, `${zone} ${instant} ${wall} ${back}`)
        assert.equal(
          instantToWallTime(back, zone),
          wall,
          `${zone} ${instant} ${wall} ${back}`,
        )
      }
    }
  }
})

test('what tells entries apart is the start of a pass, else the expiry date, else nothing', () => {
  assert.equal(
    whenText(
      { startDate: '2026-11-14', expiresAt: '2027-01-01' },
      BERLIN,
      'en-GB',
    ),
    formatStart({ startDate: '2026-11-14' }, BERLIN, 'en-GB')?.place,
  )
  assert.equal(
    whenText({ expiresAt: '2027-01-01' }, BERLIN, 'en-GB'),
    '2027-01-01',
  )
  assert.equal(whenText({}, BERLIN, 'en-GB'), null)
  assert.equal(whenText(null, BERLIN, 'en-GB'), null)
})
