// Part of `pnpm check:permissions` (spec 127, FR-010, FR-011): the states a view holds, and what a
// question, a failure and "allow recommended" do with them.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  nextTick,
  readonly,
  ref,
  shallowReadonly,
  shallowRef,
  watch,
} from 'vue'

import { recommendedToAsk } from '../src/lib/permissions/registry.ts'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'

type Entry = { permission: string; state: string }

function load(
  answer: (command: string, args?: Record<string, unknown>) => unknown,
) {
  const calls: string[] = []
  const toasts: string[] = []
  const modules: Record<string, unknown> = {
    '@tauri-apps/api/core': {
      invoke: async (command: string, args?: Record<string, unknown>) => {
        calls.push(args ? `${command}:${String(args.permission)}` : command)
        return await answer(command, args)
      },
    },
    'vue-sonner': { toast: { error: (m: string) => toasts.push(m) } },
    '~/lib/permissions/registry': { recommendedToAsk },
  }
  const { usePermissions } = runComposable(
    composablePath('usePermissions'),
    (specifier) => modules[specifier],
    {
      ref,
      shallowRef,
      watch,
      readonly,
      shallowReadonly,
      onMounted: () => {},
      useAppReturn: () => {},
      useErrorString: () => ({
        errString: (error: unknown) => String(error),
      }),
    },
  ) as {
    usePermissions: (options?: { reportUnread: boolean }) => {
      entries: { value: Entry[] | null }
      failed: { value: boolean }
      busy: { value: string | null }
      readAsync: () => Promise<void>
      allowRecommendedAsync: () => Promise<void>
    }
  }
  // `another` is a second view of the same window, as a hint beside the permissions page.
  return { view: usePermissions(), another: usePermissions, calls, toasts }
}

test('a state that cannot be read keeps its row and says so', async () => {
  const listed = [{ permission: 'camera', state: 'unknown' }]
  const { view, toasts } = load(() => listed)
  await view.readAsync()
  assert.deepEqual(view.entries.value, listed)
  assert.deepEqual(toasts, ['permissions.readFailed'])
})

test('an answer a newer read overtook is dropped', async () => {
  const answers: ((entries: Entry[]) => void)[] = []
  const { view } = load(
    () => new Promise<Entry[]>((resolve) => answers.push(resolve)),
  )
  const older = view.readAsync()
  const newer = view.readAsync()
  answers[1]!([{ permission: 'camera', state: 'granted' }])
  await newer
  answers[0]!([{ permission: 'camera', state: 'undecided' }])
  await older
  assert.equal(view.entries.value?.[0]?.state, 'granted')
})

test('"allow recommended" goes on after a failed question and reads after each', async () => {
  const { view, calls, toasts } = load((command, args) => {
    if (command === 'system_permissions_list')
      return [
        { permission: 'localNetwork', state: 'undecided' },
        { permission: 'camera', state: 'undecided' },
      ]
    if (args?.permission === 'localNetwork') throw new Error('no activity')
    return 'granted'
  })
  await view.readAsync()
  calls.length = 0
  await view.allowRecommendedAsync()
  assert.deepEqual(calls, [
    'system_permission_request:localNetwork',
    'system_permissions_list',
    'system_permission_request:camera',
    'system_permissions_list',
  ])
  assert.deepEqual(toasts, ['Error: no activity'])
  assert.equal(view.busy.value, null)
})

test('a list that cannot be read is marked until a read succeeds', async () => {
  let works = false
  const { view } = load(() => {
    if (!works) throw new Error('no plugin')
    return []
  })
  await view.readAsync()
  assert.equal(view.failed.value, true)
  assert.equal(view.entries.value, null)
  works = true
  await view.readAsync()
  assert.equal(view.failed.value, false)
})

test('what one view reads later reaches a view that stayed mounted', async () => {
  let state = 'denied'
  const { view, another } = load(() => [{ permission: 'contacts', state }])
  const hint = another({ reportUnread: false })
  await hint.readAsync()
  state = 'granted'
  await view.readAsync()
  await nextTick()
  assert.equal(hint.entries.value?.[0]?.state, 'granted')
})

test('a view of single permissions does not report one it cannot read', async () => {
  const { another, toasts } = load(() => [
    { permission: 'camera', state: 'unknown' },
  ])
  await another({ reportUnread: false }).readAsync()
  assert.deepEqual(toasts, [])
})

test("another view's older answer does not undo a newer one", async () => {
  const answers: ((entries: Entry[]) => void)[] = []
  const { view, another } = load(
    () => new Promise<Entry[]>((resolve) => answers.push(resolve)),
  )
  const hint = another()
  const older = hint.readAsync()
  const newer = view.readAsync()
  answers[1]!([{ permission: 'camera', state: 'granted' }])
  await newer
  answers[0]!([{ permission: 'camera', state: 'undecided' }])
  await older
  await nextTick()
  assert.equal(view.entries.value?.[0]?.state, 'granted')
  assert.equal(hint.entries.value?.[0]?.state, 'granted')
})
