// Run with `node --test scripts/check-onboarding-state.ts`. Spec 127 (research R12, R1): what the
// back gesture does on the first start, and that leaving it holds.
import assert from 'node:assert/strict'
import { dirname, resolve } from 'node:path'
import test from 'node:test'
import { fileURLToPath } from 'node:url'
import * as vue from 'vue'
import * as pages from '../src/lib/onboarding/pages.ts'
import { runComposable } from './lib/composable-sandbox.ts'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')

function load(invoke: (command: string) => Promise<unknown>) {
  const calls: string[] = []
  const mod = runComposable(
    resolve(root, 'src/composables/useOnboarding.ts'),
    (specifier) => {
      if (specifier === 'vue') return vue
      if (specifier === '../lib/onboarding/pages.ts') return pages
      if (specifier === 'vue-sonner') return { toast: { error: () => {} } }
      if (specifier === '@tauri-apps/api/core')
        return {
          invoke: (command: string) => {
            calls.push(command)
            return invoke(command)
          },
        }
      throw new Error(`unexpected import '${specifier}'`)
    },
  ) as { useOnboarding: () => ReturnType<Onboarding> }
  return { ...mod.useOnboarding(), calls }
}

type Onboarding =
  typeof import('../src/composables/useOnboarding.ts').useOnboarding

test('back goes a page back and leaves the app on the first one', () => {
  const onboarding = load(async () => undefined)
  assert.equal(onboarding.backPressed(), false, 'not running: no say')

  onboarding.start()
  onboarding.next()
  assert.equal(onboarding.page.value, 'vault')
  assert.equal(onboarding.backPressed(), true)
  assert.equal(onboarding.page.value, 'welcome')
  assert.deepEqual(onboarding.calls, [])
  assert.equal(onboarding.backPressed(), true)
  assert.deepEqual(onboarding.calls, ['platform_leave_app'])
})

test('back closes what the page has open and keeps the page', () => {
  const onboarding = load(async () => undefined)
  onboarding.start()
  onboarding.next()
  let closed = 0
  onboarding.pageBack.value = () => {
    closed++
    return true
  }
  assert.equal(onboarding.backPressed(), true)
  assert.equal(closed, 1)
  assert.equal(onboarding.page.value, 'vault')

  onboarding.pageBack.value = () => false
  onboarding.backPressed()
  assert.equal(onboarding.page.value, 'welcome')
})

test('over the workspace back does nothing', () => {
  const onboarding = load(async () => undefined)
  onboarding.covering.value = true
  assert.equal(onboarding.backPressed(), true)
  assert.deepEqual(onboarding.calls, [])
})

test('leaving holds even when the mark cannot be written', async () => {
  const onboarding = load(async (command) => {
    if (command === 'onboarding_leave') throw new Error('read only')
    return true
  })
  assert.equal(await onboarding.dueAsync(), true)
  await onboarding.leaveAsync()
  assert.equal(await onboarding.dueAsync(), false)
  assert.equal(onboarding.running.value, false)
})
