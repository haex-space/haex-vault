// Spec 126 FR-017: what is covered must name apps that exist.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'

import { coveredForAgent } from '../src/lib/desktop/cover.ts'

test('the password manager and the wallet are covered, under their app ids', () => {
  const apps = readFileSync(
    new URL('../src/lib/wm/apps.ts', import.meta.url),
    'utf8',
  )
  const ids = [...apps.matchAll(/id: '(system\.[a-z]+)'/g)].map((m) => m[1]!)
  assert.deepEqual(ids.filter(coveredForAgent).sort(), [
    'system.passwords',
    'system.wallet',
  ])
})
