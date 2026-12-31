// Tests of scripts/lib/testSnapshot.ts, run by `pnpm check:worktrees`.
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
import { dirname, join } from 'node:path'
import { test } from 'node:test'

import {
  removeAbandoned,
  snapshotPaths,
  splitArguments,
  takeSnapshot,
  type BinariesList,
} from './lib/testSnapshot.ts'

function scratch(): string {
  return mkdtempSync(join(tmpdir(), 'haex-snapshot-'))
}

function put(path: string, content: string): void {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, content)
}

function listOf(target: string): BinariesList {
  return {
    'rust-build-meta': {
      'target-directory': target,
      'base-output-directories': ['debug'],
      'non-test-binaries': { app: [{ path: 'debug/app' }] },
      'build-script-out-dirs': { app: 'debug/build/app-1/out' },
      'linked-paths': [
        'debug/build/dep-2/out',
        'debug/build/app-1/out/lib',
        '../outside',
      ],
    },
    'rust-binaries': {
      'app::a': { 'binary-path': join(target, 'debug/deps/a-1') },
    },
  }
}

test('build and run arguments are split at the first --', () => {
  assert.deepEqual(splitArguments(['--lib']), { build: ['--lib'], run: [] })
  assert.deepEqual(splitArguments(['--lib', '--', 'name', '--', 'x']), {
    build: ['--lib'],
    run: ['name', '--', 'x'],
  })
  assert.deepEqual(splitArguments(['-p', 'haex', '--test', 'a']).run, [])
  assert.deepEqual(
    splitArguments(['--color', 'never', '-P', 'ci', '--build-jobs', '4']).run,
    [],
  )
  assert.throws(() => splitArguments(['--lib', 'name']), /after --/)
})

test('a snapshot holds what the run needs and nothing outside the target', () => {
  const target = scratch()
  const destination = scratch()
  try {
    put(join(target, 'debug/deps/a-1'), 'test')
    put(join(target, 'debug/deps/stale-0'), 'old')
    put(join(target, 'debug/app'), 'app')
    put(join(target, 'debug/libspeech.so'), 'lib')
    put(join(target, 'debug/build/app-1/out/generated'), 'out')
    assert.ok(!snapshotPaths(listOf(target)).includes('../outside'))
    // Inside a folder that is copied anyway.
    assert.ok(
      !snapshotPaths(listOf(target)).includes('debug/build/app-1/out/lib'),
    )
    put(join(target, 'debug/build/app-1/out/lib/x.a'), 'x')
    takeSnapshot(listOf(target), destination)
    // A later build replaces the program; the copy keeps what was built.
    writeFileSync(join(target, 'debug/deps/a-1'), 'another worktree')
    assert.equal(
      readFileSync(join(destination, 'debug/deps/a-1'), 'utf8'),
      'test',
    )
    for (const path of [
      'debug/app',
      'debug/libspeech.so',
      'debug/build/app-1/out/generated',
    ])
      assert.ok(existsSync(join(destination, path)), path)
    assert.ok(!existsSync(join(destination, 'debug/deps/stale-0')))
  } finally {
    rmSync(target, { recursive: true, force: true })
    rmSync(destination, { recursive: true, force: true })
  }
})

test('only snapshots of ended processes are removed', () => {
  const runs = scratch()
  try {
    const gone = join(runs, '999999999')
    const own = join(runs, String(process.pid))
    for (const folder of [gone, own]) mkdirSync(folder)
    removeAbandoned(runs)
    assert.ok(!existsSync(gone))
    assert.ok(existsSync(own))
  } finally {
    rmSync(runs, { recursive: true, force: true })
  }
})
