import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction } from '../lib/settings.ts'

// Spec 122 (stage 1): a version newer than the tested ones. The vendor's "newest" is asked when the
// view opens, installing it needs a confirmation, nothing is downloaded when it is declined, the
// installed version is held back only where the agent profile asks, and going back restores the
// tested one. The release is served from this device and signed with the throwaway key of the Rust
// fixtures (`cli_tools/fixtures/release`), whose manifest lists `program.sh` as version 9.9.9.

const TESTED = '1.0.0'
const NEWEST = '9.9.9'
const STANDARD_PROFILE_ID = '61705f70-726f-6669-6c65-5f7374640083'
const fixture = (name: string) =>
  readFileSync(
    new URL(
      `../../../src-tauri/src/cli_tools/fixtures/release/${name}`,
      import.meta.url,
    ),
  )

interface ToolStatus {
  vendor: string
  installedVersion: string | null
  rating: string | null
}

interface Rights {
  delegate?: { autonomy: string; deny: string[] } | null
}

scenario('cli-tools-untested', { timeoutMs: 300_000 }, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'cli-tools-untested-vault' })

  const tested = `#!/bin/sh\necho "claude ${TESTED}"\n`
  const files: Record<string, Buffer | string> = {
    [`/claude-${TESTED}`]: tested,
    '/latest': `${NEWEST}\n`,
    [`/${NEWEST}/manifest.json`]: fixture('manifest.json'),
    [`/${NEWEST}/manifest.json.sig`]: fixture('manifest.json.sig'),
    [`/${NEWEST}/linux-x64/claude`]: fixture('program.sh'),
    [`/${NEWEST}/linux-arm64/claude`]: fixture('program.sh'),
  }
  const requests: string[] = []
  const server = createServer((request, response) => {
    requests.push(request.url ?? '')
    const body = files[request.url ?? '']
    if (body === undefined) {
      response.writeHead(404).end()
      return
    }
    response.writeHead(200, { 'content-type': 'application/octet-stream' })
    response.end(body)
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
  const programRequests = () =>
    requests.filter((url) => url.startsWith(`/${NEWEST}/`))
  try {
    const artifact = {
      url: `${base}/claude-${TESTED}`,
      sha256: createHash('sha256').update(tested).digest('hex'),
      size: tested.length,
      kind: 'file',
    }
    const executable = {
      'linux-x64': 'claude',
      'linux-arm64': 'claude',
      'darwin-x64': 'claude',
      'darwin-arm64': 'claude',
      'win32-x64': 'claude.exe',
      'win32-arm64': 'claude.exe',
    }
    const catalog = {
      schema: 1,
      vendors: [
        {
          vendor: 'claude',
          display_name: 'Claude Code',
          download_hosts: ['downloads.claude.ai'],
          executable,
          env_set: [{ name: 'DISABLE_UPDATES', value: '1' }],
          config_env: 'CLAUDE_CONFIG_DIR',
          updates: {
            minimum: TESTED,
            blocked: [],
            latest_url: `${base}/latest`,
            manifest_url: `${base}/{version}/manifest.json`,
            download_url: `${base}/{version}/{platform}/{executable}`,
            release_key: fixture('key.asc').toString(),
            release_key_fingerprint: fixture('key.fpr').toString().trim(),
          },
          versions: [
            {
              version: TESTED,
              platforms: {
                'linux-x64': artifact,
                'linux-arm64': artifact,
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

    const status = async (): Promise<ToolStatus> => {
      const all = unwrap(
        'cli_tools_status',
        await instance.invoke('cli_tools_status', {}),
      ) as ToolStatus[]
      const claude = all.find((tool) => tool.vendor === 'claude')
      assert.ok(claude, 'the catalog lists Claude Code')
      return claude
    }
    const displayed = (testId: string) =>
      instance.exec<boolean>(
        `return document.querySelector('[data-testid="${testId}"]') !== null`,
        [],
      )
    const heldBack = async () =>
      unwrap(
        'cli_delegate_unverified_approvals',
        await instance.invoke('cli_delegate_unverified_approvals', {}),
      ) as string[]
    const setStandard = async (autonomy: 'standard' | 'ungated') => {
      const detail = unwrap(
        'agent_profile_get',
        await instance.invoke('agent_profile_get', {
          args: { id: STANDARD_PROFILE_ID },
        }),
      ) as { rights: Rights }
      unwrap(
        'agent_profile_rights_set',
        await instance.invoke('agent_profile_rights_set', {
          args: {
            id: STANDARD_PROFILE_ID,
            rights: { ...detail.rights, delegate: { autonomy, deny: [] } },
          },
        }),
      )
    }

    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/providers/claude',
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await instance.waitForDisplayed('settings-row-cli-tool-claude')

    // 1. The tested version first; opening the view has asked for the newest one.
    await instance.click('cli-tool-install-claude')
    await ctx.waitFor(
      'the tested version is installed',
      async () => (await status()).installedVersion === TESTED,
    )
    await ctx.waitFor('the untested update is offered', () =>
      displayed('cli-tool-update-claude'),
    )
    assert.equal((await status()).rating, 'tested')
    assert.ok(requests.includes('/latest'), `asked: ${requests}`)
    ctx.step('the newest version is asked when the view opens')

    // 2. Declined: nothing is downloaded.
    await instance.click('cli-tool-update-claude')
    await ctx.waitFor('the confirmation', () =>
      displayed('cli-tool-untested-dialog'),
    )
    await instance.click('cli-tool-untested-keep')
    await ctx.waitFor(
      'the confirmation is closed',
      async () => !(await displayed('cli-tool-untested-dialog')),
    )
    assert.deepEqual(programRequests(), [], 'nothing before the confirmation')
    assert.equal((await status()).installedVersion, TESTED)
    ctx.step('declining downloads nothing')

    // 3. Confirmed: verified, installed, rated as untested.
    await instance.click('cli-tool-update-claude')
    await ctx.waitFor('the confirmation', () =>
      displayed('cli-tool-untested-install'),
    )
    await instance.click('cli-tool-untested-install')
    await ctx.waitFor(
      'the untested version is in use',
      async () => (await status()).installedVersion === NEWEST,
    )
    assert.equal((await status()).rating, 'untested')
    await ctx.waitFor('the way back is offered', () =>
      displayed('cli-tool-revert-claude'),
    )
    assert.equal(programRequests().length, 3, `asked: ${programRequests()}`)
    ctx.step('the confirmed version is verified and installed')

    // 4. Held back only where the profile asks.
    await setStandard('ungated')
    assert.deepEqual(await heldBack(), [])
    await setStandard('standard')
    assert.deepEqual(await heldBack(), ['claude'])
    ctx.step('an asking profile holds the untested version back')

    // 5. Back to the tested one.
    await instance.click('cli-tool-revert-claude')
    await ctx.waitFor(
      'the tested version is in use again',
      async () => (await status()).installedVersion === TESTED,
    )
    assert.equal((await status()).rating, 'tested')
    assert.deepEqual(await heldBack(), [])
    ctx.step('going back restores the tested version and lifts the hold')
  } finally {
    await new Promise<void>((resolve) => server.close(() => resolve()))
  }
})
