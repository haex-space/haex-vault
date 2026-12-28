// Part of `pnpm check:settings`: the buttons of an agent's question rest for a moment when another
// question takes its place (spec 021 FR-022), so a click does not answer the one not yet read.
import assert from 'node:assert/strict'
import { test, mock } from 'node:test'
import { effectScope, nextTick, ref } from 'vue'

import { SWAP_DELAY_MS, useSwapDelay } from '../src/composables/useSwapDelay.ts'

test('only a swap from one question to another holds the buttons, for a moment', async () => {
  mock.timers.enable({ apis: ['setTimeout'] })
  const id = ref<string | undefined>()
  const scope = effectScope()
  const swapping = scope.run(() => useSwapDelay(() => id.value))!

  id.value = 'first'
  await nextTick()
  assert.equal(swapping.value, false)

  id.value = 'second'
  await nextTick()
  assert.equal(swapping.value, true)
  mock.timers.tick(SWAP_DELAY_MS)
  assert.equal(swapping.value, false)

  scope.stop()
  mock.timers.reset()
})
