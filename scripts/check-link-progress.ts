// Part of `pnpm check:link` (spec 106, FR-001 to FR-003, SC-001): what the link transfer shows next to
// its bar, in size and speed. Pure functions only, so a failing case names the input.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { linkPercent, sizeText } from '../src/lib/sync/linkProgress.ts'
import { downloadSpeed, type ProgressSample } from '../src/lib/transferSpeed.ts'

test('a known transfer reads as done and total in MB', () => {
  assert.deepEqual(sizeText({ done: 212e6, total: 480e6 }), {
    done: '212',
    total: '480',
    unit: 'MB',
  })
})

test('a small transfer keeps one decimal so the two numbers still differ', () => {
  assert.deepEqual(sizeText({ done: 2.1e6, total: 4.8e6 }), {
    done: '2.1',
    total: '4.8',
    unit: 'MB',
  })
})

test('below one MB it reads in kB, whole numbers', () => {
  assert.deepEqual(sizeText({ done: 300_000, total: 800_000 }), {
    done: '300',
    total: '800',
    unit: 'kB',
  })
})

test('nothing is shown while the total is not known or empty', () => {
  assert.equal(sizeText(null), null)
  assert.equal(sizeText(undefined), null)
  assert.equal(sizeText({ done: 0, total: 0 }), null)
  assert.equal(sizeText({ done: 5, total: -1 }), null)
})

test('a start of the transfer is 0 of the total, never NaN', () => {
  assert.deepEqual(sizeText({ done: 0, total: 480e6 }), {
    done: '0',
    total: '480',
    unit: 'MB',
  })
})

test('done is clamped to the total', () => {
  assert.deepEqual(sizeText({ done: 500e6, total: 480e6 }), {
    done: '480',
    total: '480',
    unit: 'MB',
  })
})

test('the percent is null while unknown, 100 for an empty snapshot, capped at 100', () => {
  assert.equal(linkPercent(null), null)
  assert.equal(linkPercent(undefined), null)
  assert.equal(linkPercent({ done: 0, total: 0 }), 100)
  assert.equal(linkPercent({ done: 50, total: 200 }), 25)
  assert.equal(linkPercent({ done: 999, total: 200 }), 100)
})

function steady(bytesPerSecond: number, seconds: number): ProgressSample[] {
  return Array.from({ length: seconds + 1 }, (_, second) => ({
    at: second * 1000,
    bytes: second * bytesPerSecond,
  }))
}

test('SC-001: a steady 8 MB/s reads within 20 % once 10 s have passed', () => {
  const speed = downloadSpeed(steady(8e6, 10), 10_000)
  assert.ok(speed !== null, 'a speed after 10 s of samples')
  assert.ok(
    Math.abs(speed - 8e6) <= 0.2 * 8e6,
    `speed ${speed} is not within 20 % of 8 MB/s`,
  )
})

test('SC-001: the speed is gone once 5 s have passed without a new sample', () => {
  assert.equal(downloadSpeed(steady(8e6, 10), 15_000), null)
})

test('no speed from a single sample or from less than half a second', () => {
  assert.equal(downloadSpeed([{ at: 0, bytes: 0 }], 100), null)
  assert.equal(
    downloadSpeed(
      [
        { at: 0, bytes: 0 },
        { at: 400, bytes: 1e6 },
      ],
      400,
    ),
    null,
  )
})
