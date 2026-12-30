import assert from 'node:assert/strict'
import type { InvokeResult } from '../lib/platform/host.ts'
import { startAbacusStandIn } from '../lib/abacus-stand-in.ts'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'

// Spec 096 US1 and US2: Abacus AI is installed into the vault from a server on this device (a
// stand-in catalog and a script for the program) and connected through the device sign-in against
// a stand-in of the sign-in service (`providers/abacus_stand_in.rs`, debug builds only). The
// connect asks for no key and no terminal: the e-mail address starts it, the service confirms
// the code, and the device code lands as a credential entry of the password manager, not in the
// provider row. Disconnecting removes the row and the entry. Sending a request through the stub
// program is the integration test `cli_delegate_abacus_run` (this suite has no delegate chat).
// Written for the manual dispatch of the suite; it was not run locally.

const EMAIL = 'someone@example.invalid'

/** The command answered and refused. */
function refused(result: InvokeResult): boolean {
  return 'ok' in result && !result.ok
}

interface Provider {
  id: string
  kind: string
  adapter: string | null
  credentials?: unknown
  hasCredentials?: boolean
}

scenario('abacus-connect', { timeoutMs: 240_000 }, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'abacus-vault' })

  const standIn = await startAbacusStandIn(instance)
  const { calls, bodies } = standIn
  try {
    // Connecting needs the tool in this vault first: the flow ends before any request goes out.
    const early = await instance.invoke('connect_cli_delegate', {
      args: { vendor: 'abacusai', name: 'Abacus AI', email: EMAIL },
    })
    assert.ok(refused(early), 'a vault without the tool does not connect')
    assert.deepEqual(
      calls.filter((call) => call.startsWith('POST')),
      [],
      'no sign-in request before the tool is installed',
    )
    ctx.step('connecting waits for the installed tool and sends nothing before')

    unwrap(
      'cli_tools_install',
      await instance.invoke('cli_tools_install', { vendor: 'abacusai' }),
    )

    const missingEmail = await instance.invoke('connect_cli_delegate', {
      args: { vendor: 'abacusai', name: 'Abacus AI' },
    })
    assert.ok(refused(missingEmail), 'the e-mail address is required')

    const connected = unwrap(
      'connect_cli_delegate',
      await instance.invoke('connect_cli_delegate', {
        args: { vendor: 'abacusai', name: 'Abacus AI', email: EMAIL },
      }),
    ) as { status: string }
    assert.equal(connected.status, 'connected')
    const start = bodies.find((body) => body.includes('email'))
    assert.ok(start, 'the sign-in sent the e-mail address')
    assert.equal(JSON.parse(start).email, EMAIL)
    ctx.step('the device sign-in connects without a key and without a terminal')

    const providers = unwrap(
      'list_providers',
      await instance.invoke('list_providers', {}),
    ) as Provider[]
    const rows = providers.filter(
      (row) => row.kind === 'cli_delegate' && row.adapter === 'abacusai',
    )
    assert.equal(rows.length, 1, 'exactly one Abacus row')
    assert.ok(
      !JSON.stringify(rows[0]).includes(standIn.deviceCode(EMAIL)),
      'the provider row holds no secret',
    )
    ctx.step('one provider row, and the device code is not in it')

    // Spec 121 FR-010: signing out keeps the row and the program, drops the credential, and a new
    // connect reuses the row.
    const listRows = async () =>
      (
        unwrap(
          'list_providers',
          await instance.invoke('list_providers', {}),
        ) as Provider[]
      ).filter(
        (row) => row.kind === 'cli_delegate' && row.adapter === 'abacusai',
      )
    assert.equal((await listRows())[0]?.hasCredentials, true, 'connected')
    unwrap(
      'sign_out_cli_delegate',
      await instance.invoke('sign_out_cli_delegate', {
        providerId: rows[0]!.id,
      }),
    )
    const signedOut = await listRows()
    assert.equal(signedOut.length, 1, 'the row stays')
    assert.equal(signedOut[0]?.id, rows[0]!.id, 'with its id')
    assert.equal(signedOut[0]?.hasCredentials, false, 'without a connection')
    ctx.step('signing out keeps the row and drops the connection')
    unwrap(
      'connect_cli_delegate',
      await instance.invoke('connect_cli_delegate', {
        args: {
          vendor: 'abacusai',
          name: 'Abacus AI',
          email: EMAIL,
          providerId: rows[0]!.id,
        },
      }),
    )
    const again = await listRows()
    assert.equal(again.length, 1)
    assert.equal(again[0]?.id, rows[0]!.id, 'the same row again')
    assert.equal(again[0]?.hasCredentials, true)
    ctx.step('signing in again reuses the row')

    // Disconnecting is deleting the row; the credential entry goes with the last row.
    unwrap(
      'delete_provider',
      await instance.invoke('delete_provider', { id: rows[0]!.id }),
    )
    const after = unwrap(
      'list_providers',
      await instance.invoke('list_providers', {}),
    ) as Provider[]
    assert.equal(
      after.filter((row) => row.adapter === 'abacusai').length,
      0,
      'the row is gone',
    )
    ctx.step('disconnecting removes the row')
  } finally {
    await standIn.close()
  }
})
