import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { editStandardRights } from '../lib/agent-profiles.ts'
import { scenario } from '../lib/scenario.ts'
import { createAndUnlock, unwrap } from '../lib/flows.ts'
import { runAction } from '../lib/settings.ts'
import { tarGz } from '../lib/tar.ts'

// Spec 122 (stage 2): an untested Codex version. The newest one is the vendor's latest release;
// its package is taken only when the release's checksum file and the asset's digest agree and its
// layout is the known one. The release is served from this device.

const TESTED = '1.0.0'
const NEWEST = '9.9.9'

interface ToolStatus {
  vendor: string
  installedVersion: string | null
  rating: string | null
}

/** A package as Codex ships it, with a shell script for the program. */
const release = (version: string) =>
  tarGz([
    {
      path: 'bin/codex',
      content: `#!/bin/sh\necho "codex-cli ${version}"\n`,
      mode: 0o755,
    },
    { path: 'codex-package.json', content: '{"layoutVersion":1}' },
  ])

const sha256 = (bytes: Buffer) =>
  createHash('sha256').update(bytes).digest('hex')

scenario('cli-tools-codex-untested', { timeoutMs: 300_000 }, async (ctx) => {
  const instance = await ctx.startInstance()
  await createAndUnlock(instance, { name: 'cli-tools-codex-vault' })

  const tested = release(TESTED)
  const newest = release(NEWEST)
  const assets = ['codex-x64.tar.gz', 'codex-arm64.tar.gz']
  const files: Record<string, Buffer | string> = {
    [`/${TESTED}.tar.gz`]: tested,
    '/latest': JSON.stringify({ tag_name: `rust-v${NEWEST}` }),
    [`/tags/${NEWEST}`]: JSON.stringify({
      tag_name: `rust-v${NEWEST}`,
      assets: assets.map((name) => ({
        name,
        size: newest.length,
        digest: `sha256:${sha256(newest)}`,
      })),
    }),
    [`/${NEWEST}/SHA256SUMS`]: assets
      .map((name) => `${sha256(newest)}  ${name}\n`)
      .join(''),
    ...Object.fromEntries(assets.map((name) => [`/${NEWEST}/${name}`, newest])),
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
  try {
    const artifact = {
      url: `${base}/${TESTED}.tar.gz`,
      sha256: sha256(tested),
      size: tested.length,
      kind: 'tar.gz',
      unpacked_size: 4096,
    }
    const catalog = {
      schema: 1,
      vendors: [
        {
          vendor: 'codex',
          display_name: 'Codex',
          download_hosts: ['github.com'],
          executable: {
            'linux-x64': 'bin/codex',
            'linux-arm64': 'bin/codex',
          },
          config_env: 'CODEX_HOME',
          layout: {
            file: 'codex-package.json',
            field: 'layoutVersion',
            value: 1,
          },
          updates: {
            minimum: TESTED,
            blocked: [],
            latest_url: `${base}/latest`,
            download_url: `${base}/{version}/{asset}`,
            verifier: {
              kind: 'github_release',
              release_url: `${base}/tags/{version}`,
              checksums_url: `${base}/{version}/SHA256SUMS`,
              tag_prefix: 'rust-v',
              assets: {
                'linux-x64': assets[0],
                'linux-arm64': assets[1],
              },
            },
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
      const codex = all.find((tool) => tool.vendor === 'codex')
      assert.ok(codex, 'the catalog lists Codex')
      return codex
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

    const opened = await runAction(instance, 'wm.app.open', {
      appId: 'system.settings',
      at: '/ai/providers/codex',
    })
    assert.ok(opened.ok, JSON.stringify(opened))
    await instance.waitForDisplayed('settings-row-cli-tool-codex')

    await instance.click('cli-tool-install-codex')
    await ctx.waitFor(
      'the tested version is installed',
      async () => (await status()).installedVersion === TESTED,
    )
    await ctx.waitFor('the untested update is offered', () =>
      displayed('cli-tool-update-codex'),
    )
    ctx.step('the latest release is asked when the view opens')

    await instance.click('cli-tool-update-codex')
    await ctx.waitFor('the confirmation', () =>
      displayed('cli-tool-untested-install'),
    )
    await instance.click('cli-tool-untested-install')
    await ctx.waitFor(
      'the untested version is in use',
      async () => (await status()).installedVersion === NEWEST,
    )
    assert.equal((await status()).rating, 'untested')
    ctx.step('the package with agreeing sums is installed')

    await editStandardRights(instance, {
      delegate: { autonomy: 'standard', deny: [] },
    })
    assert.deepEqual(await heldBack(), ['codex'])
    await ctx.waitFor('the way back is offered', () =>
      displayed('cli-tool-revert-codex'),
    )
    await instance.click('cli-tool-revert-codex')
    await ctx.waitFor(
      'the tested version is in use again',
      async () => (await status()).installedVersion === TESTED,
    )
    assert.deepEqual(await heldBack(), [])
    ctx.step('an asking profile holds it back, and going back lifts that')
  } finally {
    await new Promise<void>((resolve) => server.close(() => resolve()))
  }
})
