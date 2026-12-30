// Part of `pnpm check:files` (spec 131): the places a folder dialog starts with.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { devicePlaces } from '../src/lib/files/devicePlaces.ts'

test('known places come first, then the drives that are mounted', () => {
  const sources = {
    known: [{ name: 'home', path: '/home/u' }],
    drives: [
      { id: 'a', label: 'Stick', path: '/media/stick' },
      { id: 'b', label: null, path: '/mnt/data' },
      { id: 'c', label: 'Locked', path: null },
    ],
  }
  assert.deepEqual(
    devicePlaces(sources, (name) => `place ${name}`).map((p) => [
      p.label,
      p.path,
    ]),
    [
      ['place home', '/home/u'],
      ['Stick', '/media/stick'],
      ['/mnt/data', '/mnt/data'],
    ],
  )
})
