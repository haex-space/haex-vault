// `--scenario`: the exact scenario names a run is limited to (issue #1336, CI-1: the CI's smoke run).
import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { runCli } from '../cli.ts'
import { setup } from './cli-test-setup.ts'

describe('runCli --scenario', () => {
  it('runs exactly the scenarios named by --scenario', async () => {
    const t = setup()
    try {
      assert.equal(
        await runCli(['--scenario', 'c', '--scenario', 'a'], {}, t.deps),
        0,
      )
      assert.deepEqual(t.inputs[0].names, ['a', 'c'])
    } finally {
      t.cleanup()
    }
  })

  it('exits 2 and runs nothing when --scenario names no scenario', async () => {
    const t = setup()
    try {
      assert.equal(
        await runCli(['--scenario', 'a', '--scenario', 'gone'], {}, t.deps),
        2,
      )
      assert.ok(!t.calls.includes('scenarios'))
      assert.match(t.lines.join('\n'), /no scenario named gone/)
    } finally {
      t.cleanup()
    }
  })
})
