// Part of `pnpm check:controller` (spec 131): which control a direction leads to.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { nearestInDirection, type Box } from '../src/lib/controller/spatial.ts'

const box = (left: number, top: number, width = 80, height = 30): Box => ({
  left,
  top,
  right: left + width,
  bottom: top + height,
})

// A prompt: a checkbox on the left, below it two buttons on the right.
const checkbox = box(10, 100, 20, 20)
const deny = box(200, 160)
const allow = box(290, 160)

test('down from the checkbox reaches the nearer button', () => {
  assert.equal(nearestInDirection(checkbox, [deny, allow], 'down'), 0)
})

test('left and right move along a row', () => {
  assert.equal(nearestInDirection(deny, [allow], 'right'), 0)
  assert.equal(nearestInDirection(allow, [deny, checkbox], 'left'), 0)
})

test('up goes back to the checkbox', () => {
  assert.equal(nearestInDirection(deny, [allow, checkbox], 'up'), 1)
})

test('there is no wrap-around', () => {
  assert.equal(nearestInDirection(allow, [deny, checkbox], 'right'), null)
  assert.equal(nearestInDirection(checkbox, [deny, allow], 'up'), null)
})

test('the next row wins over a farther one, whatever its column', () => {
  const rows = [box(10, 40), box(10, 80), box(200, 40)]
  assert.equal(nearestInDirection(box(10, 0), rows, 'down'), 0)
})
