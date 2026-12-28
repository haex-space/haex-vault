// A selection that leaves no scenario: it must not end as a passed run in which nothing was tested.
import { describe, it } from 'node:test'
import assert from 'node:assert/strict'
import { runCli } from '../cli.ts'
import { setup } from './cli-test-setup.ts'

describe('runCli with a selection that leaves no scenario', () => {
  for (const [title, argv] of [
    ['--grep takes a text, not a pattern', ['--grep', 'a|b']],
    [
      '--scenario and --grep exclude each other',
      ['--scenario', 'a', '--grep', 'b'],
    ],
    [
      'a shard is no excuse when the whole selection is empty',
      ['--shard', '1/2', '--grep', 'a|b'],
    ],
  ] as const) {
    it(`exits 2 before anything starts: ${title}`, async () => {
      const t = setup()
      try {
        assert.equal(await runCli([...argv], {}, t.deps), 2)
        assert.deepEqual(t.calls, [])
        assert.match(
          t.lines.join('\n'),
          /no scenario to run: the options select none/,
        )
      } finally {
        t.cleanup()
      }
    })
  }

  it('names the scenarios the platform leaves out', async () => {
    const t = setup({ scenarioNames: () => ['a', 'extension-files'] })
    try {
      assert.equal(
        await runCli(
          ['--platform', 'android', '--grep', 'extension-files'],
          {},
          t.deps,
        ),
        2,
      )
      assert.deepEqual(t.calls, [])
      assert.match(
        t.lines.join('\n'),
        /no scenario to run: not on android: extension-files/,
      )
    } finally {
      t.cleanup()
    }
  })

  it('passes an empty shard while another one runs the selection', async () => {
    const t = setup({ scenarioNames: () => ['a', 'b'] })
    try {
      assert.equal(
        await runCli(['--shard', '2/2', '--grep', 'a'], {}, t.deps),
        0,
      )
      assert.deepEqual(t.calls, [])
      assert.match(
        t.lines.join('\n'),
        /no scenario in this shard; the others run: a/,
      )
    } finally {
      t.cleanup()
    }
  })

  it('refuses an empty shard when the platform leaves the whole selection out', async () => {
    const t = setup({ scenarioNames: () => ['a', 'extension-files'] })
    try {
      assert.equal(
        await runCli(
          [
            '--platform',
            'android',
            '--shard',
            '2/2',
            '--grep',
            'extension-files',
          ],
          {},
          t.deps,
        ),
        2,
      )
      assert.deepEqual(t.calls, [])
    } finally {
      t.cleanup()
    }
  })
})
