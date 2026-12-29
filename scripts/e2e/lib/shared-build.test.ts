import assert from 'node:assert/strict'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, it } from 'node:test'

import { stageSharedBuild, usesSharedTarget } from './shared-build.ts'

describe('stageSharedBuild', () => {
  it('copies the programs out before it frees the lock', async (t) => {
    const root = mkdtempSync(join(tmpdir(), 'haex-stage-'))
    t.after(() => rmSync(root, { recursive: true, force: true }))
    const target = join(root, '.worktrees', '.targets', 'shared')
    const debug = join(target, 'debug')
    const app = join(debug, 'haex')
    const events: string[] = []
    const write = (name: string) => writeFileSync(join(debug, name), name)

    const staged = await stageSharedBuild({
      repoRoot: root,
      env: { CARGO_TARGET_DIR: target },
      app: { path: app, source: 'built' },
      runDir: join(root, 'run'),
      marker: 'm',
      build: async () => {
        mkdirSync(debug, { recursive: true })
        write('haex')
        write('libspeech.so')
      },
      buildHelpers: async () => {
        for (const name of ['nostr_relay', 'blossom', 'bridge_client'])
          write(`e2e_${name}`)
      },
      lock: async () => ({
        release: async () => {
          events.push(String(existsSync(join(root, 'run', 'debug', 'haex'))))
          writeFileSync(app, 'another build')
        },
      }),
    })

    assert.deepEqual(events, ['true'])
    assert.equal(readFileSync(staged.appPath, 'utf8'), 'haex')
    assert.ok(existsSync(join(root, 'run', 'debug', 'libspeech.so')))
    assert.equal(Object.keys(staged.env).length, 3)
    staged.dispose()
    assert.equal(existsSync(staged.appPath), false)
  })

  it('leaves any other target alone', async () => {
    assert.equal(usesSharedTarget('/r/src-tauri/target'), false)
    let built = false
    const staged = await stageSharedBuild({
      repoRoot: '/r',
      env: {},
      app: { path: '/r/src-tauri/target/debug/haex', source: 'built' },
      runDir: '/nowhere',
      marker: 'm',
      build: async () => {
        built = true
      },
      lock: () => assert.fail('no lock outside the shared target'),
    })
    assert.ok(built)
    assert.equal(staged.appPath, '/r/src-tauri/target/debug/haex')
    assert.deepEqual(staged.env, {})
  })
})
