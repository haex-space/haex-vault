// The file browser's preferences and a change made before they are read (spec 044, spec 071).
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { createAfterLoad } from '../src/lib/files/afterLoad.ts'

/** Pins stored as `stored`, whose read ends with `finish` or `fail`. */
function pins(stored: string[]) {
  const state = { pins: [] as string[], saved: [] as string[][], refused: 0 }
  let reads = 0
  let finish = () => {}
  let fail = () => {}
  const { ensureLoaded, change } = createAfterLoad(
    () => {
      reads += 1
      return new Promise<void>((resolve, reject) => {
        finish = () => {
          state.pins = [...stored]
          resolve()
        }
        fail = () => reject(new Error('unreadable'))
      })
    },
    () => (state.refused += 1),
  )
  const pin = (name: string) =>
    change(() => {
      state.pins = [...state.pins, name]
      state.saved.push(state.pins)
    })
  return {
    state,
    ensureLoaded,
    pin,
    finish: () => finish(),
    fail: () => fail(),
    reads: () => reads,
  }
}

test('a folder pinned before the stored pins are read joins them', async () => {
  const { state, ensureLoaded, pin, finish, reads } = pins(['old'])
  void ensureLoaded()
  const pinned = pin('new')
  assert.deepEqual(state.saved, [])
  finish()
  await pinned
  assert.deepEqual(state.pins, ['old', 'new'])
  assert.deepEqual(state.saved, [['old', 'new']])
  assert.equal(reads(), 1)
})

test('changes made while the read runs keep their order', async () => {
  const { state, pin, finish } = pins([])
  const both = Promise.all([pin('a'), pin('b')])
  finish()
  await both
  assert.deepEqual(state.pins, ['a', 'b'])
})

test('after the read a change applies at once', async () => {
  const { state, ensureLoaded, pin, finish } = pins(['old'])
  const loaded = ensureLoaded()
  finish()
  await loaded
  void pin('new')
  assert.deepEqual(state.pins, ['old', 'new'])
})

test('a failed read refuses the change, saves nothing and is tried again', async () => {
  const { state, pin, fail, finish, reads } = pins(['old'])
  const refused = pin('a')
  fail()
  await refused
  assert.deepEqual(state.saved, [])
  assert.equal(state.refused, 1)
  const pinned = pin('b')
  finish()
  await pinned
  assert.deepEqual(state.saved, [['old', 'b']])
  assert.equal(reads(), 2)
})
