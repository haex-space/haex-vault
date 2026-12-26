// Part of `pnpm check:passwords` (spec 034-password-manager, FR-003): the code timer of the TOTP
// block (src/components/passwords/TotpCode.vue).
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { setImmediate } from 'node:timers/promises'

import { loadScriptSetup } from './lib/script-setup-sandbox.ts'

test('a code that arrives after the block is gone starts no timer', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval', 'Date'] })
  const answers: Array<() => void> = []
  const block = loadScriptSetup<object>(
    'src/components/passwords/TotpCode.vue',
    [],
    {
      props: { itemId: 'a', state: 'valid' },
      useErrorString: () => ({ errString: String }),
      imports: { 'vue-sonner': { toast: { error: assert.fail } } },
      autoImports: {
        usePasswords: () => ({
          totpCodeAsync: () =>
            new Promise((resolve) => {
              answers.push(() =>
                resolve({ code: '123456', remainingSeconds: 1, period: 30 }),
              )
            }),
        }),
      },
    },
  )
  const mounted = block.mount()
  await block.unmount()
  answers[0]!()
  await mounted
  t.mock.timers.tick(5000)
  await setImmediate()
  assert.equal(answers.length, 1, 'no further code is asked for')
})
