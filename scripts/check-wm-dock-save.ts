// Part of `pnpm check:wm-state` (spec 045-dock): a dock that cannot be saved or read says so.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'
import * as vue from 'vue'

import * as dockLogic from '../src/lib/wm/dock.ts'
import { APPS } from './lib/wm-fixtures.ts'
import { composablePath, runComposable } from './lib/composable-sandbox.ts'

test('a failed dock save and the failed re-read after it show as toasts', async () => {
  const toasts: string[] = []
  const imports: Record<string, unknown> = {
    vue,
    'vue-sonner': { toast: { error: (text: string) => toasts.push(text) } },
    '~/lib/wm/dock': dockLogic,
    '~/composables/usePreferences': {
      usePreferences: () => ({
        getPrefAsync: async () => {
          throw new Error('read refused')
        },
        setPrefAsync: async () => {
          throw new Error('write refused')
        },
      }),
    },
  }
  const { useDock } = runComposable(
    composablePath('useDock'),
    (specifier) => imports[specifier],
    {
      useDevice: () => ({
        currentDeviceInfoAsync: async () => ({ vaultDeviceUuid: 'device' }),
      }),
      useWindowManagerStore: () => ({ apps: () => APPS, compact: false }),
      useErrorString: () => ({ errString: String }),
    },
  )

  await useDock().pinAsync('alpha.not.pinned')
  await setImmediate()

  assert.deepEqual(toasts, ['wm.dock.saveFailed', 'wm.dock.loadFailed'])
})
