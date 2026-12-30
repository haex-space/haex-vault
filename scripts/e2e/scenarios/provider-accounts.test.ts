import assert from 'node:assert/strict'
import { startAbacusStandIn } from '../lib/abacus-stand-in.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { scenario } from '../lib/scenario.ts'
import { runAction, waitForLocation } from '../lib/settings.ts'

// Spec 128 US1 and US3: two Abacus AI accounts side by side, one row each. A third sign-in that is
// cancelled leaves nothing. Removing one account keeps the other with its sign-in, and the program
// stays. The accounts are connected against the sign-in stand-in; the list and the removal go
// through the views.

const FIRST = 'first@example.invalid'
const SECOND = 'second@example.invalid'
const THIRD = 'third@example.invalid'

interface Provider {
  id: string
  kind: string
  adapter: string | null
  name: string
  hasCredentials?: boolean
}

scenario('provider-accounts', { timeoutMs: 240_000 }, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'provider-accounts-vault' })
  const standIn = await startAbacusStandIn(instance, [THIRD])

  const accounts = async () =>
    (
      unwrap(
        'list_providers',
        await instance.invoke('list_providers', {}),
      ) as Provider[]
    ).filter((row) => row.adapter === 'abacusai')
  const connect = async (name: string, email: string) =>
    unwrap(
      'connect_cli_delegate',
      await instance.invoke('connect_cli_delegate', {
        args: { vendor: 'abacusai', name, email },
      }),
    )

  try {
    unwrap(
      'cli_tools_install',
      await instance.invoke('cli_tools_install', { vendor: 'abacusai' }),
    )
    await connect('Work', FIRST)
    await connect('Private', SECOND)
    const two = await accounts()
    assert.equal(two.length, 2, 'two accounts of one vendor')
    assert.ok(two.every((row) => row.hasCredentials))
    const work = two.find((row) => row.name === 'Work')
    const other = two.find((row) => row.name === 'Private')
    assert.ok(work && other, JSON.stringify(two.map((row) => row.name)))
    ctx.step('two accounts are connected side by side')

    // The third sign-in is started without waiting for it: it ends only by the cancel.
    await instance.exec(
      `window.__e2eThird = window.__TAURI_INTERNALS__
         .invoke('connect_cli_delegate', { args: arguments[0] })
         .then(() => 'connected', () => 'refused')`,
      [{ vendor: 'abacusai', name: 'Third', email: THIRD }],
    )
    await ctx.waitFor('the third sign-in waits for its code', async () =>
      standIn.bodies.some((body) => body.includes('CODE-2')),
    )
    unwrap(
      'cancel_cli_delegate_connect',
      await instance.invoke('cancel_cli_delegate_connect', {
        vendor: 'abacusai',
      }),
    )
    assert.equal(
      await instance.exec<string>(`return window.__e2eThird`, []),
      'refused',
    )
    assert.equal((await accounts()).length, 2, 'a cancel leaves no row')
    ctx.step('a cancelled third sign-in leaves nothing')

    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/providers',
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await waitForLocation(instance, 'ai.providers')
    const rowsInList = () =>
      instance.exec<string[]>(
        `return [...document.querySelectorAll('[data-testid="settings-row-cli-tool-abacusai"]')]
           .map((row) => row.getAttribute('data-provider-id') ?? '')`,
        [],
      )
    await ctx.waitFor(
      'the list has one row per account',
      async () => (await rowsInList()).length === 2,
    )
    assert.deepEqual((await rowsInList()).sort(), [work.id, other.id].sort())
    ctx.step('the list shows one row per account')

    await instance.exec(
      `document.querySelector('[data-provider-id="' + arguments[0] + '"] button').click()`,
      [other.id],
    )
    await waitForLocation(instance, 'ai.providers.provider')
    await instance.waitForDisplayed('cli-delegate-remove-abacusai', 20_000)
    await instance.click('cli-delegate-remove-abacusai')
    await instance.waitForDisplayed('cli-delegate-remove-confirm-abacusai')
    await instance.click('cli-delegate-remove-confirm-abacusai')
    await ctx.waitFor(
      'the removed account is gone',
      async () => (await accounts()).length === 1,
    )
    const left = await accounts()
    assert.equal(left[0]?.id, work.id, 'the other account stays')
    assert.equal(left[0]?.hasCredentials, true, 'with its sign-in')
    // The marker alone would not show a lost entry: read the device code of the one left.
    const overview = unwrap(
      'passwords_load_overview',
      await instance.invoke('passwords_load_overview', {}),
    ) as { headers: { id: string; title: string | null }[] }
    const codes: string[] = []
    for (const header of overview.headers) {
      const secret = unwrap(
        'passwords_reveal',
        await instance.invoke('passwords_reveal', {
          args: { itemId: header.id, field: { kind: 'password' } },
        }),
      ) as { value: string }
      codes.push(secret.value)
    }
    assert.ok(
      codes.includes(standIn.deviceCode(FIRST)),
      'the entry of the account that stays',
    )
    assert.ok(
      !codes.includes(standIn.deviceCode(SECOND)),
      'the entry of the removed account is gone',
    )
    ctx.step('removing one account keeps the other with its sign-in')

    unwrap(
      'sign_out_cli_delegate',
      await instance.invoke('sign_out_cli_delegate', { providerId: work.id }),
    )
    const signedOut = await accounts()
    assert.equal(signedOut.length, 1, 'signing out keeps the row')
    assert.equal(signedOut[0]?.hasCredentials, false)
    const tools = unwrap(
      'cli_tools_status',
      await instance.invoke('cli_tools_status', {}),
    ) as { vendor: string; installedVersion?: string | null }[]
    assert.ok(
      tools.find((tool) => tool.vendor === 'abacusai')?.installedVersion,
      'the program stays',
    )
    ctx.step('signing out keeps the row, and the program stays')
  } finally {
    await standIn.close()
  }
})
