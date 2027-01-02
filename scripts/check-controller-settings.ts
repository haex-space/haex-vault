// Part of `pnpm check:controller` (spec 131 FR-020): what was set last is what is stored.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'
import * as vue from 'vue'

import { composablePath, runComposable } from './lib/composable-sandbox.ts'

function setUp() {
  const controllerScheme = vue.ref<unknown>({ confirm: 0 })
  const pending: (() => void)[] = []
  const db = {
    stored: JSON.stringify({ confirm: 0 }),
    /** What another window writes right after a save of this one. */
    otherWindow: '',
  }
  const wait = () => new Promise<void>((resolve) => pending.push(resolve))
  const imports: Record<string, unknown> = {
    vue,
    'vue-sonner': { toast: { error: () => {} } },
    '#haex-ui/lib/controller/scheme': {
      controllerScheme,
      parseControllerScheme: (value: unknown) => value,
    },
    '~/composables/usePreferences': {
      usePreferences: () => ({
        getPrefAsync: async () => {
          const read = db.stored
          await wait()
          return read
        },
        setPrefAsync: async (_scope: unknown, _key: string, value: string) => {
          await wait()
          db.stored = db.otherWindow || value
        },
      }),
    },
  }
  const { useControllerSettings } = runComposable(
    composablePath('useControllerSettings'),
    (specifier) => imports[specifier],
    {
      useDevice: () => ({
        currentDeviceInfoAsync: async () => ({ vaultDeviceUuid: 'device' }),
      }),
      useErrorString: () => ({ errString: String }),
    },
  )
  return { settings: useControllerSettings(), controllerScheme, pending, db }
}

/** Lets the calls that are under way finish, the newest first. */
async function finish(pending: (() => void)[]) {
  await setImmediate()
  while (pending.length) {
    pending.pop()!()
    await setImmediate()
  }
}

test('two quick changes are stored in the order they were made', async () => {
  const { settings, pending, db } = setUp()
  const saves = [
    settings.saveAsync({ confirm: 3 }),
    settings.saveAsync({ confirm: 0 }),
  ]
  await finish(pending)
  await Promise.all(saves)
  assert.equal(db.stored, JSON.stringify({ confirm: 0 }))
})

test('a read that began before a change does not take it back', async () => {
  const { settings, pending, controllerScheme } = setUp()
  const load = settings.loadAsync()
  await setImmediate()
  const save = settings.saveAsync({ confirm: 3 })
  await setImmediate()
  // The save finishes first, then the old read.
  pending.pop()!()
  await save
  await finish(pending)
  await load
  assert.deepEqual(controllerScheme.value, { confirm: 3 })
})

test('a change from another window during a save is read after it', async () => {
  const { settings, pending, db, controllerScheme } = setUp()
  const save = settings.saveAsync({ confirm: 3 })
  await setImmediate()
  // The other window's change is announced before this save is reported done.
  db.otherWindow = JSON.stringify({ confirm: 5 })
  const load = settings.loadAsync()
  await finish(pending)
  await Promise.all([save, load])
  assert.deepEqual(controllerScheme.value, { confirm: 5 })
})

test('an older read that answers last does not replace a newer one', async () => {
  const { settings, pending, db, controllerScheme } = setUp()
  const older = settings.loadAsync()
  await setImmediate()
  db.stored = JSON.stringify({ confirm: 5 })
  const newer = settings.loadAsync()
  // The newest call finishes first.
  await finish(pending)
  await Promise.all([older, newer])
  assert.deepEqual(controllerScheme.value, { confirm: 5 })
})
