// `pnpm check:worktrees`: the build lock (scripts/lib/buildLock.ts).
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  statSync,
  utimesSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'

import {
  acquireBuildLock,
  refreshPathCrates,
  waiting,
} from './lib/buildLock.ts'

const noFlock = spawnSync('flock', ['--version']).error !== undefined
const folder = () => mkdtempSync(join(tmpdir(), 'haex-build-lock-'))
const free = (path: string) =>
  spawnSync('flock', ['--nonblock', path, 'true']).status === 0
const pause = () => new Promise((done) => setTimeout(done, 50))

test(
  'waiters get the lock in the order they came',
  { skip: noFlock },
  async (t) => {
    const dir = folder()
    t.after(() => rmSync(dir, { recursive: true, force: true }))
    const options = { path: join(dir, 'lock'), pollMs: 5, print: () => {} }
    const first = await acquireBuildLock('first', options)
    assert.equal(free(options.path), false)

    const order: string[] = []
    const take = async (name: string) => {
      const lock = await acquireBuildLock(name, options)
      order.push(name)
      await lock.release()
    }
    const second = take('second')
    await pause()
    const third = take('third')
    await pause()
    assert.deepEqual(order, [])

    await first.release()
    await Promise.all([second, third])
    assert.deepEqual(order, ['second', 'third'])
    assert.equal(free(options.path), true)
  },
)

test('the ticket of a process that is gone does not block the line', (t) => {
  const queue = folder()
  t.after(() => rmSync(queue, { recursive: true, force: true }))
  const gone = spawnSync('true').pid
  writeFileSync(join(queue, `000000000000001-${gone}-0000`), 'gone')
  const ours = `000000000000002-${process.pid}-0000`
  writeFileSync(join(queue, ours), 'ours')
  assert.deepEqual(waiting(queue), [ours])
})

test('path crates of this worktree get a new modification time', (t) => {
  const root = folder()
  t.after(() => rmSync(root, { recursive: true, force: true }))
  const file = join(root, 'src-tauri', 'crates', 'a', 'src', 'lib.rs')
  mkdirSync(join(file, '..'), { recursive: true })
  writeFileSync(file, '')
  utimesSync(file, new Date(0), new Date(0))
  refreshPathCrates(root)
  assert.ok(statSync(file).mtimeMs > 0)
})
