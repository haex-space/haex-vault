// `pnpm check:model-checks` (spec 113-protocol-hygiene-probes): the load status line of a model whose
// checks run, and the control that ends the wait. Pure module, loaded with Node type-stripping like
// check-chat-model-search.ts.
import assert from 'node:assert/strict'
import { test } from 'node:test'

import { canSkipChecks, loadingLabelKey } from '../src/lib/models/loadPhase.ts'

test('the phase checking has its own status line and offers Skip', () => {
  assert.equal(loadingLabelKey('checking'), 'chat.loading.checking')
  assert.equal(canSkipChecks('checking'), true)
})

test('no other phase offers Skip', () => {
  for (const phase of [
    'connecting',
    'loading',
    'cuda-jit-warmup',
    'ready',
    null,
  ]) {
    assert.equal(canSkipChecks(phase), false, String(phase))
  }
})

test('the other phases keep their status lines and a finished load has none', () => {
  assert.equal(loadingLabelKey('connecting'), 'chat.loading.connecting')
  assert.equal(loadingLabelKey('loading'), 'chat.loading.loading')
  assert.equal(loadingLabelKey('cuda-jit-warmup'), 'chat.loading.cudaJitWarmup')
  assert.equal(loadingLabelKey('ready'), null)
  assert.equal(loadingLabelKey(null), null)
})
