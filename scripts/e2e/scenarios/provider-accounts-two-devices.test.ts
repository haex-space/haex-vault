import assert from 'node:assert/strict'
import { startAbacusStandIn } from '../lib/abacus-stand-in.ts'
import type { AbacusStandIn } from '../lib/abacus-stand-in.ts'
import { unwrap } from '../lib/flows.ts'
import type { FlowInstance } from '../lib/flows.ts'
import { scenario } from '../lib/scenario.ts'

// Spec 128 US4: two devices of one user each connect an Abacus AI account under the same name while
// the other is not running. After they sync, both list both accounts, under two different names, and
// each has the password entry of both.

const ON_LAPTOP = 'laptop@example.invalid'
const ON_PHONE = 'phone@example.invalid'
const NAME = 'Abacus AI'

interface Provider {
  id: string
  adapter: string | null
  name: string
  hasCredentials: boolean
}

async function accounts(page: FlowInstance): Promise<Provider[]> {
  const rows = unwrap(
    'list_providers',
    await page.invoke('list_providers', {}),
  ) as Provider[]
  return rows.filter((row) => row.adapter === 'abacusai')
}

/** The device code in every password entry of the vault on `page`. */
async function storedCodes(page: FlowInstance): Promise<string[]> {
  const overview = unwrap(
    'passwords_load_overview',
    await page.invoke('passwords_load_overview', {}),
  ) as { headers: { id: string }[] }
  const codes: string[] = []
  for (const header of overview.headers) {
    const secret = unwrap(
      'passwords_reveal',
      await page.invoke('passwords_reveal', {
        args: { itemId: header.id, field: { kind: 'password' } },
      }),
    ) as { value: string }
    codes.push(secret.value)
  }
  return codes
}

async function connect(
  page: FlowInstance,
  email: string,
): Promise<AbacusStandIn> {
  const standIn = await startAbacusStandIn(page)
  unwrap(
    'cli_tools_install',
    await page.invoke('cli_tools_install', { vendor: 'abacusai' }),
  )
  unwrap(
    'connect_cli_delegate',
    await page.invoke('connect_cli_delegate', {
      args: { vendor: 'abacusai', name: NAME, email },
    }),
  )
  return standIn
}

scenario(
  'provider-accounts-two-devices',
  { timeoutMs: 420_000 },
  async (ctx) => {
    const group = await ctx.group({ users: { anna: ['laptop', 'phone'] } })
    const laptop = group.device('anna/laptop')
    const phone = group.device('anna/phone')

    await phone.stop()
    const first = await connect(laptop.page, ON_LAPTOP)
    ctx.onTeardown(() => first.close())
    await laptop.stop()

    await phone.start()
    const second = await connect(phone.page, ON_PHONE)
    ctx.onTeardown(() => second.close())
    assert.equal(
      (await accounts(phone.page)).length,
      1,
      'the phone has not met the laptop yet',
    )
    ctx.step('each device connected an account on its own')

    await laptop.start()
    const expected = [first.deviceCode(ON_LAPTOP), second.deviceCode(ON_PHONE)]
    const seen: string[][] = []
    for (const [device, page] of [
      ['laptop', laptop.page],
      ['phone', phone.page],
    ] as const) {
      let last = ''
      await ctx
        .waitFor(
          `the ${device} to hold both accounts with their sign-ins`,
          async () => {
            const rows = await accounts(page)
            const codes = await storedCodes(page)
            last = JSON.stringify({
              rows: rows.map((row) => [row.name, row.hasCredentials]),
              entries: codes.length,
            })
            return (
              rows.length === 2 &&
              rows.every((row) => row.hasCredentials) &&
              expected.every((code) => codes.includes(code))
            )
          },
          { timeoutMs: 60_000, fixed: true },
        )
        .catch((error: unknown) => {
          throw new Error(`${String(error)}; last seen: ${last}`)
        })
      seen.push((await accounts(page)).map((row) => row.name).sort())
    }
    assert.deepEqual(seen[0], [NAME, `${NAME} 2`], 'two different names')
    assert.deepEqual(seen[1], seen[0], 'the same names on both devices')
    ctx.step('both devices list both accounts under the same two names')
  },
)
