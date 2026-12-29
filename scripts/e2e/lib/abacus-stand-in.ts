import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { unwrap } from './flows.ts'
import type { FlowInstance } from './flows.ts'
import { reachFromDevice } from './platform/reach.ts'

// Abacus AI for the suite: a server on this device that is the catalog's download (a script for
// the program) and the device sign-in service (`providers/abacus_stand_in.rs`, debug builds only).
// Every e-mail address gets its own user code and device code.

const VERSION = '9.9.9'
const PROGRAM = `#!/bin/sh\necho "Abacus.AI CLI version ${VERSION}"\n`

export interface AbacusStandIn {
  /** `METHOD path` of every request, in order. */
  calls: string[]
  /** The body of every POST, in order. */
  bodies: string[]
  deviceCode: (email: string) => string
  close: () => Promise<void>
}

/**
 * Starts the server and points the vault of `instance` at it. An address in `unconfirmed` gets a
 * code that is never confirmed, so its sign-in waits until it is cancelled.
 */
export async function startAbacusStandIn(
  instance: FlowInstance,
  unconfirmed: readonly string[] = [],
): Promise<AbacusStandIn> {
  const calls: string[] = []
  const bodies: string[] = []
  const emails: string[] = []
  const userCode = (email: string) => `CODE-${emails.indexOf(email)}`
  const deviceCode = (email: string) => `placeholder-device-code-of-${email}`

  const server = createServer((request, response) => {
    const url = request.url ?? ''
    calls.push(`${request.method} ${url}`)
    if (request.method === 'GET' && url === '/abacusai') {
      response.writeHead(200, { 'content-type': 'application/octet-stream' })
      response.end(PROGRAM)
      return
    }
    let body = ''
    request.on('data', (chunk) => (body += String(chunk)))
    request.on('end', () => {
      bodies.push(body)
      const answer = (value: unknown) => {
        response.writeHead(200, { 'content-type': 'application/json' })
        response.end(JSON.stringify(value))
      }
      if (url === '/api/_authenticateDeviceForCodeLlm') {
        const { email } = JSON.parse(body) as { email: string }
        if (!emails.includes(email)) emails.push(email)
        answer({
          success: true,
          result: {
            verificationUri: 'https://example.invalid/device',
            userCode: userCode(email),
            pollingInterval: 1,
          },
        })
      } else if (url === '/api/_pollDeviceCode') {
        const code = (JSON.parse(body) as { userCode: string }).userCode
        const email = emails.find((known) => userCode(known) === code)
        answer(
          email && !unconfirmed.includes(email)
            ? {
                success: true,
                result: {
                  deviceCode: deviceCode(email),
                  chatWebUrl: 'https://example.invalid/chat',
                },
              }
            : { success: false },
        )
      } else {
        answer({ success: false })
      }
    })
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const { port } = server.address() as AddressInfo
  const close = () =>
    new Promise<void>((resolve) => server.close(() => resolve()))

  try {
    reachFromDevice(port)
    const artifact = {
      url: `http://127.0.0.1:${port}/abacusai`,
      sha256: createHash('sha256').update(PROGRAM).digest('hex'),
      size: PROGRAM.length,
      kind: 'file',
    }
    const catalog = {
      schema: 1,
      vendors: [
        {
          vendor: 'abacusai',
          display_name: 'Abacus AI',
          download_hosts: ['static.abacus.ai'],
          executable: {
            'linux-x64': 'abacusai',
            'linux-x64-baseline': 'abacusai',
            'linux-arm64': 'abacusai',
            'darwin-x64': 'abacusai',
            'darwin-arm64': 'abacusai',
            'win32-x64': 'abacusai.exe',
            'win32-arm64': 'abacusai.exe',
          },
          env_set: [{ name: 'ABACUS_AUTO_UPDATE', value: 'off' }],
          env_remove_prefixes: ['ABACUS_', 'ABACUSAI_', 'CODELLM_'],
          config_env: 'ABACUSAI_CODING_AGENT_DIR',
          versions: [
            {
              version: VERSION,
              platforms: {
                'linux-x64': artifact,
                'linux-x64-baseline': artifact,
                'linux-arm64': artifact,
                'darwin-x64': artifact,
                'darwin-arm64': artifact,
              },
            },
          ],
        },
      ],
    }
    unwrap(
      'e2e_stand_in_cli_tools',
      await instance.invoke('e2e_stand_in_cli_tools', {
        catalogJson: JSON.stringify(catalog),
      }),
    )
    unwrap(
      'e2e_stand_in_abacus_signin',
      await instance.invoke('e2e_stand_in_abacus_signin', {
        baseUrl: `http://127.0.0.1:${port}`,
      }),
    )
  } catch (error) {
    await close()
    throw error
  }
  return { calls, bodies, deviceCode, close }
}
